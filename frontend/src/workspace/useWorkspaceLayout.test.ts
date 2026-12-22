import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { ServerMessage } from '../api/types';
import type { LayoutDocument } from '../api/uiState';
import type { MahcodeSocket } from '../api/ws';
import { createDefaultSessionLayout } from '../layout/model';
import { openSessionOp } from './layoutOps';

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
  useMemo: <T,>(fn: () => T) => fn(),
  useEffect: (fn: () => void | (() => void)) => {
    hookState.effects.push(fn);
  },
}));

import { useWorkspaceLayout } from './useWorkspaceLayout';

const flushMicrotasks = () => new Promise((resolve) => setTimeout(resolve, 0));

function makeSocket() {
  const listeners = new Set<MessageListener>();
  const socket = {
    onMessage: vi.fn((fn: MessageListener) => {
      listeners.add(fn);
      return () => listeners.delete(fn);
    }),
  } as unknown as MahcodeSocket;
  const emit = (message: ServerMessage) => listeners.forEach((fn) => fn(message));
  return { socket, emit };
}

describe('useWorkspaceLayout', () => {
  beforeEach(() => {
    resetHooks();
  });

  it('ignores remote workspace_layout_changed events and does not hijack tabs', async () => {
    const initial = createDefaultSessionLayout('s1', 't1', 'g1');
    const remote = openSessionOp('s9', { tabId: 'tr', groupId: 'gr' })(initial);
    const initialDoc: LayoutDocument = { workspace_id: 'ws-1', revision: 1, layout: initial };
    const request = vi.fn(async () => initialDoc);
    const api = { workspaceClient: () => ({ request }) } as unknown as ApiClient;
    const { socket, emit } = makeSocket();

    const render = () => {
      hookState.cursor = 0;
      return useWorkspaceLayout({
        api,
        socket,
        workspaceId: 'ws-1',
        initialSessionId: () => 's1',
      });
    };

    render();
    hookState.effects.forEach((fn) => {
      const cleanup = fn();
      if (cleanup) hookState.cleanups.push(cleanup);
    });
    hookState.effects = [];
    await flushMicrotasks();

    const loaded = render();
    expect(loaded?.ready).toBe(true);
    expect(loaded?.focusedSessionId).toBe('s1');
    expect(Object.values(loaded!.layout.tabs).map((t) => t.ref)).toEqual(['s1']);
    expect(socket.onMessage).not.toHaveBeenCalled();

    // Even if a remote event is emitted, this device's tabs and focus stay untouched.
    emit({
      kind: 'event',
      type: 'workspace_layout_changed',
      workspace_id: 'ws-1',
      revision: 2,
      layout: remote,
    });
    emit({
      kind: 'event',
      type: 'workspace_layout_changed',
      workspace_id: 'ws-1',
      revision: 3,
    });
    await flushMicrotasks();

    const afterEvent = render();
    expect(afterEvent?.focusedSessionId).toBe('s1');
    expect(Object.values(afterEvent!.layout.tabs).map((t) => t.ref)).toEqual(['s1']);
    expect(request).toHaveBeenCalledTimes(1);
  });
});
