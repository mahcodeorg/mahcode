import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { KeyboardEvent, ReactElement, ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import type { FileMatch } from '../../api/files';
import type { MentionItem } from '../../lib/mentions';

type HookSlot = unknown;
const hookState = vi.hoisted(() => ({
  slots: [] as HookSlot[],
  cursor: 0,
  effects: [] as { deps?: unknown[]; create: () => void | (() => void); cleanup?: () => void }[],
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
    for (const entry of pending) entry.create();
  },
}));

const depsChanged = (prev?: unknown[], next?: unknown[]) => {
  if (!prev || !next || prev.length !== next.length) return true;
  return next.some((v, i) => !Object.is(v, prev[i]));
};

vi.mock('react', async () => {
  const actual = await vi.importActual<typeof import('react')>('react');
  const scheduleEffect = (idx: number, create: () => void | (() => void), deps?: unknown[]) => {
    const prev = hookState.slotEffects.get(idx);
    if (!prev || depsChanged(prev.deps, deps)) {
      hookState.effects.push({
        deps,
        create: () => {
          prev?.cleanup?.();
          const cleanup = create();
          hookState.slotEffects.set(idx, { deps, cleanup: typeof cleanup === 'function' ? cleanup : undefined });
        },
      });
    }
  };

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
    useCallback<T extends (...args: never[]) => unknown>(fn: T, deps: unknown[]) {
      const idx = hookState.cursor++;
      const prev = hookState.slots[idx] as { deps: unknown[]; value: T } | undefined;
      if (!prev || depsChanged(prev.deps, deps)) {
        hookState.slots[idx] = { deps, value: fn };
        return fn;
      }
      return prev.value;
    },
    useEffect(create: () => void | (() => void), deps?: unknown[]) {
      const idx = hookState.cursor++;
      scheduleEffect(idx, create, deps);
    },
    useLayoutEffect(create: () => void | (() => void), deps?: unknown[]) {
      const idx = hookState.cursor++;
      scheduleEffect(idx, create, deps);
    },
    useSyncExternalStore<T>(_subscribe: unknown, getSnapshot: () => T) {
      return getSnapshot();
    },
  };
});

vi.mock('react/compiler-runtime', () => ({
  c(size: number) {
    const idx = hookState.cursor++;
    if (!(idx in hookState.slots)) {
      hookState.slots[idx] = new Array(size).fill(Symbol.for('react.memo_cache_sentinel'));
    }
    return hookState.slots[idx] as unknown[];
  },
}));

vi.mock('../ui/Popover', () => ({
  Popover: ({ children }: { children: ReactNode }) => <div data-testid="popover">{children}</div>,
}));

import { Composer } from './Composer';
import { MentionMenu, mentionOptionId } from './MentionMenu';
import { FILE_SEARCH_DEBOUNCE_MS } from './useMentionMenu';

function findElement(node: ReactNode, predicate: (el: ReactElement) => boolean): ReactElement | null {
  if (!node || typeof node !== 'object') return null;
  if (Array.isArray(node)) {
    for (const child of node) {
      const found = findElement(child, predicate);
      if (found) return found;
    }
    return null;
  }
  const el = node as ReactElement<{ children?: ReactNode }>;
  if (predicate(el)) return el;
  if (el.props?.children) return findElement(el.props.children, predicate);
  return null;
}

function enterEvent(): KeyboardEvent<HTMLTextAreaElement> {
  return {
    key: 'Enter',
    shiftKey: false,
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    nativeEvent: { isComposing: false },
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
  } as unknown as KeyboardEvent<HTMLTextAreaElement>;
}

describe('Composer @ file mentions', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    hookState.reset();
    const store = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => store.set(k, v),
      removeItem: (k: string) => store.delete(k),
    });
    vi.stubGlobal('window', {
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      matchMedia: () => ({ matches: false }),
    });
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      cb(0);
      return 0;
    });
  });

  afterEach(() => {
    hookState.reset();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('shows server files for @src/ma, inserts @src/main.rs on Enter, and keeps menu open on dir pick', async () => {
    const loadMentions = vi.fn().mockResolvedValue([
      { kind: 'skill', name: 'review', description: 'Code review', source: 'builtin' },
    ] satisfies MentionItem[]);

    const searchFiles = vi.fn<(q: string) => Promise<FileMatch[]>>().mockImplementation(async (q) => {
      if (q === 'src/ma') {
        return [
          { path: 'src/main.rs', kind: 'file' },
          { path: 'src/map', kind: 'dir' },
        ];
      }
      if (q === 'sr') {
        return [
          { path: 'src', kind: 'dir' },
          { path: 'src/lib.rs', kind: 'file' },
        ];
      }
      if (q === 'src/') {
        return [{ path: 'src/lib.rs', kind: 'file' }];
      }
      return [];
    });

    const renderComposer = () => {
      hookState.cursor = 0;
      const tree = Composer({
        running: false,
        onSend: () => true,
        onStop: () => undefined,
        draftKey: 'draft.mentions',
        loadMentions,
        searchFiles,
      });
      hookState.flushEffects();
      return tree;
    };

    const getTextarea = (tree: ReactNode) =>
      findElement(tree, (el) => el.type === 'textarea') as ReactElement<{
        value: string;
        onChange: (e: { target: { value: string; selectionStart: number } }) => void;
        onKeyDown: (e: KeyboardEvent<HTMLTextAreaElement>) => void;
        'aria-activedescendant'?: string;
      }>;

    const getMentionMenu = (tree: ReactNode) =>
      findElement(tree, (el) => el.type === MentionMenu) as ReactElement<Parameters<typeof MentionMenu>[0]> | null;

    // 1. Type @src/ma -> debounce -> shows server files (and no skills since '/' is not a skill name char)
    let tree = renderComposer();
    getTextarea(tree).props.onChange({ target: { value: '@src/ma', selectionStart: 7 } });
    tree = renderComposer();

    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);
    await Promise.resolve();
    tree = renderComposer();

    expect(searchFiles).toHaveBeenCalledWith('src/ma');
    const menu = getMentionMenu(tree);
    expect(menu).not.toBeNull();
    expect(menu!.props.matches.map((m) => `${m.kind}:${m.name}`)).toEqual([
      'file:src/main.rs',
      'dir:src/map',
    ]);
    expect(getTextarea(tree).props['aria-activedescendant']).toBe(
      mentionOptionId({ kind: 'file', name: 'src/main.rs', description: '' }),
    );

    // Render MentionMenu HTML to verify "Files" header and split dir/basename
    const menuHtml = renderToStaticMarkup(<MentionMenu {...menu!.props} />);
    expect(menuHtml).toContain('Files');
    expect(menuHtml).toContain('src/');
    expect(menuHtml).toContain('main.rs');
    expect(menuHtml).toContain('id="mention-file-file-src%2Fmain.rs"');

    // 2. Press Enter -> inserts @src/main.rs  and closes menu
    getTextarea(tree).props.onKeyDown(enterEvent());
    tree = renderComposer();
    expect(getTextarea(tree).props.value).toBe('@src/main.rs ');
    expect(getMentionMenu(tree)).toBeNull();

    // 3. Type @sr, wait 120ms, pick dir 'src' -> inserts @src/ and keeps menu open
    getTextarea(tree).props.onChange({ target: { value: '@sr', selectionStart: 3 } });
    tree = renderComposer();
    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);
    await Promise.resolve();
    tree = renderComposer();

    const dirMenu = getMentionMenu(tree)!;
    expect(dirMenu.props.matches[0]).toEqual({ kind: 'dir', name: 'src', description: '' });
    dirMenu.props.onPick(dirMenu.props.matches[0]!);
    tree = renderComposer();

    expect(getTextarea(tree).props.value).toBe('@src/');
    expect(getMentionMenu(tree)).not.toBeNull();

    await vi.advanceTimersByTimeAsync(FILE_SEARCH_DEBOUNCE_MS);
    expect(searchFiles).toHaveBeenLastCalledWith('src/');

    // 4. Skills still work as before
    getTextarea(tree).props.onChange({ target: { value: '@rev', selectionStart: 4 } });
    tree = renderComposer();
    await Promise.resolve();
    tree = renderComposer();

    const skillMenu = getMentionMenu(tree)!;
    expect(skillMenu.props.matches[0]?.kind).toBe('skill');
    expect(skillMenu.props.matches[0]?.name).toBe('review');

    getTextarea(tree).props.onKeyDown(enterEvent());
    tree = renderComposer();
    expect(getTextarea(tree).props.value).toBe('@review ');
    expect(getMentionMenu(tree)).toBeNull();
  });
});
