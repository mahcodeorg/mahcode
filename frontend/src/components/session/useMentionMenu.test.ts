import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { KeyboardEvent } from 'react';
import type { FileMatch } from '../../api/files';
import type { MentionItem } from '../../lib/mentions';

// Minimal deterministic React hook runtime for testing hooks in Vitest's node env.
type HookSlot = unknown;
const hookState = vi.hoisted(() => ({
  slots: [] as HookSlot[],
  cursor: 0,
  effects: [] as { index: number; deps?: unknown[]; create: () => void | (() => void); cleanup?: () => void }[],
  slotEffects: new Map<number, { deps?: unknown[]; cleanup?: () => void }>(),
  reset() {
    for (const e of this.slotEffects.values()) e.cleanup?.();
    this.slots = [];
    this.cursor = 0;
    this.effects = [];
    this.slotEffects.clear();
  },
  flushEffects() {
    const pending = [...this.effects];
    this.effects = [];
    for (const entry of pending) {
      entry.cleanup?.();
      const cleanup = entry.create();
      if (typeof cleanup === 'function') entry.cleanup = cleanup;
    }
  },
}));

const depsChanged = (prev?: unknown[], next?: unknown[]) => {
  if (!prev || !next || prev.length !== next.length) return true;
  return next.some((v, i) => !Object.is(v, prev[i]));
};

vi.mock('react', async () => {
  const actual = await vi.importActual<typeof import('react')>('react');

  return {
    ...actual,
    useState<T>(initial: T | (() => T)) {
      const idx = hookState.cursor++;
      if (!(idx in hookState.slots)) {
        hookState.slots[idx] = typeof initial === 'function' ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((prev: T) => T)) => {
        const prev = hookState.slots[idx] as T;
        hookState.slots[idx] = typeof next === 'function' ? (next as (p: T) => T)(prev) : next;
      };
      return [hookState.slots[idx] as T, setState] as const;
    },
    useRef<T>(initial: T) {
      const idx = hookState.cursor++;
      if (!(idx in hookState.slots)) hookState.slots[idx] = { current: initial };
      return hookState.slots[idx] as { current: T };
    },
    useMemo<T>(factory: () => T, deps: unknown[]) {
      const idx = hookState.cursor++;
      const prev = hookState.slots[idx] as { deps: unknown[]; value: T } | undefined;
      if (!prev || depsChanged(prev.deps, deps)) {
        const value = factory();
        hookState.slots[idx] = { deps, value };
        return value;
      }
      return prev.value;
    },
    useEffect(create: () => void | (() => void), deps?: unknown[]) {
      const idx = hookState.cursor++;
      const prev = hookState.slotEffects.get(idx);
      if (!prev || depsChanged(prev.deps, deps)) {
        hookState.effects.push({
          index: idx,
          deps,
          create: () => {
            prev?.cleanup?.();
            const cleanup = create();
            hookState.slotEffects.set(idx, { deps, cleanup: typeof cleanup === 'function' ? cleanup : undefined });
            return cleanup;
          },
        });
      }
    },
  };
});

import { FILE_SEARCH_DEBOUNCE_MS, useMentionMenu } from './useMentionMenu';

function keyEvent(key: string): KeyboardEvent<HTMLTextAreaElement> {
  return {
    key,
    shiftKey: false,
    nativeEvent: { isComposing: false },
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
  } as unknown as KeyboardEvent<HTMLTextAreaElement>;
}

function createHarness(opts: {
  load?: () => Promise<MentionItem[]>;
  searchFiles?: (q: string) => Promise<FileMatch[]>;
}) {
  let text = '';
  let caret = 0;
  let result!: ReturnType<typeof useMentionMenu>;

  const render = () => {
    hookState.cursor = 0;
    result = useMentionMenu({
      text,
      caret,
      enabled: true,
      load: opts.load,
      searchFiles: opts.searchFiles,
      onApply: (nextText, nextCaret) => {
        text = nextText;
        caret = nextCaret;
      },
    });
    hookState.flushEffects();
    return result;
  };

  const setInput = (nextText: string, nextCaret = nextText.length) => {
    text = nextText;
    caret = nextCaret;
    return render();
  };

  return {
    render,
    setInput,
    get text() {
      return text;
    },
    get caret() {
      return caret;
    },
    get state() {
      return result;
    },
  };
}

describe('useMentionMenu', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    hookState.reset();
  });

  afterEach(() => {
    hookState.reset();
    vi.useRealTimers();
  });

  it('debounces file search by 120ms and queries on empty @ token', async () => {
    const searchFiles = vi.fn<(q: string) => Promise<FileMatch[]>>().mockResolvedValue([
      { path: 'src', kind: 'dir' },
      { path: 'src/main.rs', kind: 'file' },
    ]);
    const h = createHarness({ searchFiles });

    h.setInput('@');
    expect(searchFiles).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS - 1);
    expect(searchFiles).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(searchFiles).toHaveBeenCalledTimes(1);
    expect(searchFiles).toHaveBeenCalledWith('');

    h.render();
    expect(h.state.matches.map((m) => `${m.kind}:${m.name}`)).toEqual(['dir:src', 'file:src/main.rs']);

    // Rapid typing collapses into a single search after 120ms.
    h.setInput('@s');
    await vi.advanceTimersByTimeAsync(60);
    h.setInput('@sr');
    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);
    expect(searchFiles).toHaveBeenCalledTimes(2);
    expect(searchFiles).toHaveBeenLastCalledWith('sr');
  });

  it('drops stale file search responses when a newer request resolves first', async () => {
    let resolveFirst!: (v: FileMatch[]) => void;
    let resolveSecond!: (v: FileMatch[]) => void;
    const searchFiles = vi
      .fn<(q: string) => Promise<FileMatch[]>>()
      .mockImplementationOnce(() => new Promise((r) => (resolveFirst = r)))
      .mockImplementationOnce(() => new Promise((r) => (resolveSecond = r)));

    const h = createHarness({ searchFiles });

    h.setInput('@s');
    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);

    h.setInput('@src');
    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);

    expect(searchFiles).toHaveBeenCalledTimes(2);

    resolveSecond([{ path: 'src/new.rs', kind: 'file' }]);
    await Promise.resolve();
    h.render();
    expect(h.state.matches.map((m) => m.name)).toEqual(['src/new.rs']);

    // Stale first response arrives later and must be ignored.
    resolveFirst([{ path: 'stale.rs', kind: 'file' }]);
    await Promise.resolve();
    h.render();
    expect(h.state.matches.map((m) => m.name)).toEqual(['src/new.rs']);
  });

  it('hides the file section on search error without breaking skills/agents', async () => {
    const load = vi.fn().mockResolvedValue([
      { kind: 'skill', name: 'code-review', description: 'Review', source: 'builtin' },
      { kind: 'agent', name: 'coder', description: 'Code', source: 'user' },
    ] satisfies MentionItem[]);
    const searchFiles = vi.fn().mockRejectedValue(new Error('404 workspace_not_found'));

    const h = createHarness({ load, searchFiles });
    h.setInput('@co');
    await Promise.resolve();
    h.render();
    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);
    await Promise.resolve();
    h.render();

    expect(h.state.catalog.status).toBe('ready');
    expect(h.state.matches.map((m) => `${m.kind}:${m.name}`)).toEqual(['skill:code-review', 'agent:coder']);
  });

  it('caps file results at 20, preserves server order, and supports keyboard nav across sections', async () => {
    const load = vi.fn().mockResolvedValue([
      { kind: 'skill', name: 'review', description: 'Rev', source: 'builtin' },
      { kind: 'agent', name: 'reviewer', description: 'Ag', source: 'user' },
    ] satisfies MentionItem[]);
    const manyFiles: FileMatch[] = Array.from({ length: 25 }, (_, i) => ({
      path: `src/f${i}.ts`,
      kind: i === 0 ? 'dir' : 'file',
    }));
    const searchFiles = vi.fn().mockResolvedValue(manyFiles);

    const h = createHarness({ load, searchFiles });
    h.setInput('@');
    await Promise.resolve();
    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);
    await Promise.resolve();
    h.render();

    expect(h.state.matches.length).toBe(22); // 1 skill + 1 agent + 20 files
    expect(h.state.matches[2]).toEqual({ kind: 'dir', name: 'src/f0.ts', description: '' });

    // Navigate down from skill (0) -> agent (1) -> dir (2) -> file (3)
    expect(h.state.onKey(keyEvent('ArrowDown'))).toBe(true);
    h.render();
    expect(h.state.selected).toBe(1);

    expect(h.state.onKey(keyEvent('ArrowDown'))).toBe(true);
    h.render();
    expect(h.state.selected).toBe(2);

    // Pick dir at index 2 -> inserts @src/f0.ts/ and keeps menu open
    expect(h.state.onKey(keyEvent('Enter'))).toBe(true);
    expect(h.text).toBe('@src/f0.ts/');
    h.render();
    expect(h.state.open).toBe(true);
  });
});
