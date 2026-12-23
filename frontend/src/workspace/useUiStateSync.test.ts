import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { ServerMessage } from '../api/types';
import { DEFAULT_UI_PREFS, type UiStateDocument } from '../api/uiState';
import type { MahcodeSocket } from '../api/ws';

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

import { useUiStateSync } from './useUiStateSync';

const flushMicrotasks = () => new Promise((resolve) => setTimeout(resolve, 0));

function makeSocket() {
  const listeners = new Set<MessageListener>();
  const socket = {
    connectionState: 'open',
    onState: () => () => undefined,
    onMessage: (fn: MessageListener) => {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
  } as unknown as MahcodeSocket;
  const emit = (message: ServerMessage) => listeners.forEach((fn) => fn(message));
  return { socket, emit };
}

describe('useUiStateSync', () => {
  beforeEach(() => {
    resetHooks();
  });

  it('restores everything on initial load, then preserves viewport state on live ui_state_changed', async () => {
    const initialDoc: UiStateDocument = {
      revision: 3,
      prefs: {
        sidebar: { ...DEFAULT_UI_PREFS.sidebar, sort: 'recent', view: 'projects' },
        panels: {
          sidebar_open: false,
          sidebar_width: 320,
          right_panel_open: true,
          right_panel_tab: 'checks',
          right_panel_width: 480,
          status_bar_visible: false,
          status_bar_hidden: ['quota'],
        },
      },
      active_workspace_id: 'ws-desktop',
      pinned_tabs: [{ id: 'p1', kind: 'session', ref: 's1' }],
    };

    const request = vi.fn(async () => initialDoc);
    const api = { workspaceClient: () => ({ request }) } as unknown as ApiClient;
    const { socket, emit } = makeSocket();

    const render = () => {
      hookState.cursor = 0;
      return useUiStateSync(api, socket);
    };

    render();
    hookState.effects.forEach((fn) => {
      const cleanup = fn();
      if (cleanup) hookState.cleanups.push(cleanup);
    });
    hookState.effects = [];
    await flushMicrotasks();

    // Initial load restores workspace, panels, sidebar, and pinned tabs.
    const afterLoad = render();
    expect(afterLoad.ready).toBe(true);
    expect(afterLoad.activeWorkspaceId).toBe('ws-desktop');
    expect(afterLoad.prefs.panels).toEqual(initialDoc.prefs.panels);
    expect(afterLoad.prefs.sidebar.sort).toBe('recent');
    expect(afterLoad.pinnedTabs).toEqual(initialDoc.pinned_tabs);

    // Live inline ui_state_changed from another device keeps viewport local.
    const remoteInline: UiStateDocument = {
      revision: 4,
      prefs: {
        sidebar: { ...DEFAULT_UI_PREFS.sidebar, sort: 'name', view: 'bots' },
        panels: {
          sidebar_open: true,
          sidebar_width: 220,
          right_panel_open: false,
          right_panel_tab: 'notes',
          right_panel_width: 350,
          status_bar_visible: true,
        },
      },
      active_workspace_id: 'ws-phone',
      pinned_tabs: [{ id: 'p2', kind: 'session', ref: 's2' }],
    };
    emit({ kind: 'event', type: 'ui_state_changed', revision: 4, state: remoteInline });

    const afterInline = render();
    expect(afterInline.activeWorkspaceId).toBe('ws-desktop');
    expect(afterInline.prefs.panels).toEqual(initialDoc.prefs.panels);
    expect(afterInline.prefs.sidebar.sort).toBe('name');
    expect(afterInline.prefs.sidebar.view).toBe('bots');
    expect(afterInline.pinnedTabs).toEqual(remoteInline.pinned_tabs);

    // Live ui_state_changed without inline state refetches while still preserving viewport.
    const remoteRefetched: UiStateDocument = {
      ...remoteInline,
      revision: 5,
      prefs: {
        sidebar: { ...DEFAULT_UI_PREFS.sidebar, sort: 'manual', view: 'bots' },
        panels: { ...remoteInline.prefs.panels, sidebar_open: true, right_panel_tab: 'changes' },
      },
      active_workspace_id: 'ws-other',
    };
    request.mockResolvedValueOnce(remoteRefetched);
    emit({ kind: 'event', type: 'ui_state_changed', revision: 5 });
    await flushMicrotasks();

    const afterRefetch = render();
    expect(afterRefetch.activeWorkspaceId).toBe('ws-desktop');
    expect(afterRefetch.prefs.panels).toEqual(initialDoc.prefs.panels);
    expect(afterRefetch.prefs.sidebar.sort).toBe('manual');

    // Subsequent local PUT uses the advanced revision (5), not the stale initial revision (3).
    request.mockResolvedValueOnce({ ...remoteRefetched, revision: 6 });
    vi.useFakeTimers();
    try {
      afterRefetch.update({ prefs: { panels: { sidebar_open: true } } });
      await vi.advanceTimersByTimeAsync(400);
    } finally {
      vi.useRealTimers();
    }
    const putCall = (request.mock.calls as unknown[][]).find((args) => args[0] === 'PUT');
    expect(putCall?.[2]).toMatchObject({ base_revision: 5 });
  });
});
