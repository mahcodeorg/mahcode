import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../api/errors';
import type { ApiClient } from '../../api/http';
import type { ServerMessage } from '../../api/types';
import type { ProviderUsage, UsageOverview } from '../../api/usage';
import type { MahcodeSocket } from '../../api/ws';
import allOkFixture from '../../test/fixtures/usage/all-ok.json';

type MessageListener = (message: ServerMessage) => void;

const hookState = {
  cursor: 0,
  values: [] as unknown[],
  refs: [] as Array<{ current: unknown }>,
  effects: [] as Array<() => void | (() => void)>,
  cleanups: [] as Array<() => void>,
};

function resetHooks() {
  hookState.cleanups.forEach((fn) => fn());
  hookState.cleanups = [];
  hookState.cursor = 0;
  hookState.values = [];
  hookState.refs = [];
  hookState.effects = [];
}

vi.mock('react', () => ({
  useState: <T,>(init: T | (() => T)) => {
    const idx = hookState.cursor++;
    if (!(idx in hookState.values)) {
      hookState.values[idx] = typeof init === 'function' ? (init as () => T)() : init;
    }
    const setState = (next: T | ((prev: T) => T)) => {
      const prev = hookState.values[idx] as T;
      hookState.values[idx] = typeof next === 'function' ? (next as (p: T) => T)(prev) : next;
    };
    return [hookState.values[idx] as T, setState] as const;
  },
  useRef: <T,>(init: T) => {
    const idx = hookState.cursor++;
    if (!hookState.refs[idx]) {
      hookState.refs[idx] = { current: init };
    }
    return hookState.refs[idx] as { current: T };
  },
  useCallback: <T extends (...args: never[]) => unknown>(fn: T) => fn,
  useEffect: (fn: () => void | (() => void)) => {
    hookState.effects.push(fn);
  },
}));

const { useUsageOverview } = await import('./useUsageOverview');

const allOk = allOkFixture as UsageOverview;

function makeDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function installDomStubs() {
  const listeners = new Map<string, Set<() => void>>();
  (globalThis as unknown as { document: unknown }).document = {
    visibilityState: 'visible',
    addEventListener: (name: string, fn: () => void) => {
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name)!.add(fn);
    },
    removeEventListener: (name: string, fn: () => void) => {
      listeners.get(name)?.delete(fn);
    },
  };
  (globalThis as unknown as { window: unknown }).window = {
    addEventListener: (name: string, fn: () => void) => {
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name)!.add(fn);
    },
    removeEventListener: (name: string, fn: () => void) => {
      listeners.get(name)?.delete(fn);
    },
  };
}

function renderHook(api?: ApiClient, socket?: MahcodeSocket, pollMs = 10_000) {
  hookState.cursor = 0;
  hookState.effects = [];
  const res = useUsageOverview(api, socket, pollMs);
  for (const eff of hookState.effects) {
    const cleanup = eff();
    if (typeof cleanup === 'function') hookState.cleanups.push(cleanup);
  }
  return res;
}

function rerender(api?: ApiClient, socket?: MahcodeSocket, pollMs = 10_000) {
  hookState.cursor = 0;
  hookState.effects = [];
  return useUsageOverview(api, socket, pollMs);
}

beforeEach(() => {
  vi.useFakeTimers();
  resetHooks();
  installDomStubs();
});

afterEach(() => {
  resetHooks();
  vi.useRealTimers();
});

describe('useUsageOverview', () => {
  it('polls on the configured cadence and reloads on WS usage_updated', async () => {
    const getUsage = vi.fn().mockResolvedValue(allOk);
    const api = { getUsage } as unknown as ApiClient;
    let listener: MessageListener | undefined;
    const socket = {
      onMessage: (fn: MessageListener) => {
        listener = fn;
        return () => {
          listener = undefined;
        };
      },
    } as unknown as MahcodeSocket;

    renderHook(api, socket, 5000);
    await Promise.resolve();
    expect(getUsage).toHaveBeenCalledTimes(1);
    expect(rerender(api, socket, 5000).overview).toEqual(allOk);

    await vi.advanceTimersByTimeAsync(5000);
    expect(getUsage).toHaveBeenCalledTimes(2);

    listener?.({ kind: 'event', type: 'usage_updated', provider: 'claude' });
    await Promise.resolve();
    expect(getUsage).toHaveBeenCalledTimes(3);
  });

  it('ignores stale responses when a newer request finishes first', async () => {
    const first = makeDeferred<UsageOverview>();
    const second = makeDeferred<UsageOverview>();
    const getUsage = vi
      .fn()
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    const api = { getUsage } as unknown as ApiClient;

    renderHook(api, undefined, 5000);
    await vi.advanceTimersByTimeAsync(5000);
    expect(getUsage).toHaveBeenCalledTimes(2);

    const newerOverview: UsageOverview = {
      providers: [allOk.providers[0]!],
    };
    second.resolve(newerOverview);
    await Promise.resolve();
    await Promise.resolve();
    expect(rerender(api).overview).toEqual(newerOverview);

    first.resolve(allOk);
    await Promise.resolve();
    await Promise.resolve();
    expect(rerender(api).overview).toEqual(newerOverview);
  });

  it('sets overview to null without error on 404', async () => {
    const getUsage = vi
      .fn()
      .mockRejectedValue(new ApiError('Not Found', 404, 'missing'));
    const api = { getUsage } as unknown as ApiClient;

    renderHook(api, undefined, 5000);
    await Promise.resolve();
    await Promise.resolve();

    const state = rerender(api);
    expect(state.overview).toBeNull();
    expect(state.error).toBeNull();
  });

  it('marks provider as refreshing during refresh(id) and updates overview', async () => {
    const updatedClaude: ProviderUsage = {
      ...allOk.providers[0]!,
      plan: 'Updated',
    };
    const refreshDeferred = makeDeferred<ProviderUsage>();
    const api = {
      getUsage: vi.fn().mockResolvedValue(allOk),
      refreshUsage: vi.fn().mockReturnValue(refreshDeferred.promise),
    } as unknown as ApiClient;

    const initial = renderHook(api);
    await Promise.resolve();
    await Promise.resolve();

    const pending = initial.refresh('claude');
    expect(rerender(api).refreshing.has('claude')).toBe(true);

    refreshDeferred.resolve(updatedClaude);
    await pending;

    const after = rerender(api);
    expect(after.refreshing.has('claude')).toBe(false);
    expect(after.overview?.providers.find((p) => p.id === 'claude')?.plan).toBe('Updated');
  });
});
