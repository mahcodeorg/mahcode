// Sidebar preferences: pure helpers for the daemon-synced `UiPrefs` / `UiStateDocument`
// contract (§4.7, §5.2) plus legacy localStorage helpers kept for existing callers.

import { DEFAULT_UI_PREFS } from '../api/uiState';
import { DEFAULT_USAGE_PREFS } from '../api/usage';
import type {
  PutUiStateRequest,
  UiPrefs,
  UiStateDocument,
} from '../api/uiState';
import type { SidebarSort } from '../session/sidebarModel';
import type { KeyValueStore } from './servers';

const PREFIX = 'mahcode.sidebar.v1.';

export interface SidebarPrefs {
  collapsed: string[];
  sort: SidebarSort;
  showArchived: boolean;
}

export const DEFAULT_PREFS: SidebarPrefs = { collapsed: [], sort: 'recent', showArchived: false };

export function loadSidebarPrefs(store: KeyValueStore | null, serverId: string): SidebarPrefs {
  try {
    const raw = store?.getItem(PREFIX + serverId);
    if (!raw) return DEFAULT_PREFS;
    const parsed = JSON.parse(raw) as Partial<SidebarPrefs>;
    return {
      collapsed: Array.isArray(parsed.collapsed) ? parsed.collapsed.filter((id): id is string => typeof id === 'string') : [],
      sort: parsed.sort === 'name' ? 'name' : 'recent',
      showArchived: parsed.showArchived === true,
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function saveSidebarPrefs(store: KeyValueStore | null, serverId: string, prefs: SidebarPrefs): void {
  try {
    store?.setItem(PREFIX + serverId, JSON.stringify(prefs));
  } catch {
    /* storage unavailable */
  }
}

/** Toggle a collapsed tree node key in either legacy `SidebarPrefs` or synced `UiPrefs`. */
export function toggleCollapsed(prefs: SidebarPrefs, projectId: string): SidebarPrefs;
export function toggleCollapsed(prefs: UiPrefs, key: string): UiPrefs;
export function toggleCollapsed(
  prefs: SidebarPrefs | UiPrefs,
  key: string,
): SidebarPrefs | UiPrefs {
  if ('sidebar' in prefs) {
    const collapsed = prefs.sidebar.collapsed.includes(key)
      ? prefs.sidebar.collapsed.filter((id) => id !== key)
      : [...prefs.sidebar.collapsed, key];
    return { ...prefs, sidebar: { ...prefs.sidebar, collapsed } };
  }
  const collapsed = prefs.collapsed.includes(key)
    ? prefs.collapsed.filter((id) => id !== key)
    : [...prefs.collapsed, key];
  return { ...prefs, collapsed };
}

/** Check whether a tree node key (`host:<id>`, `project:<id>`, `workspace:<id>`) is collapsed. */
export function isCollapsed(prefs: UiPrefs, key: string): boolean {
  return prefs.sidebar.collapsed.includes(key);
}

/** Build a typed `PUT /api/ui-state` request from a base revision and partial patch. */
export function buildUiStatePatch(
  baseRevision: number,
  patch: PutUiStateRequest['patch'],
): PutUiStateRequest {
  return { base_revision: baseRevision, patch };
}

/** `smart` (removed) from stored state or an older daemon means `manual`. */
export function normalizeUiState(doc: UiStateDocument): UiStateDocument {
  if ((doc.prefs.sidebar.sort as string) !== 'smart') return doc;
  return { ...doc, prefs: { ...doc.prefs, sidebar: { ...doc.prefs.sidebar, sort: 'manual' } } };
}

/** Apply an incoming `UiStateDocument` only if its revision is strictly newer. */
export function applyUiStateRemote(
  current: UiStateDocument,
  incoming: UiStateDocument,
): UiStateDocument {
  return incoming.revision > current.revision ? normalizeUiState(incoming) : current;
}

/**
 * Apply a live `ui_state_changed` update from another device only if its
 * revision is strictly newer, while preserving this device's viewport state
 * (`active_workspace_id` and `prefs.panels`). Advances `revision` and keeps
 * shared preferences (`prefs.sidebar`, `pinned_tabs`) in sync.
 */
export function applyUiStateRemotePreservingViewport(
  current: UiStateDocument,
  incoming: UiStateDocument,
): UiStateDocument {
  if (incoming.revision <= current.revision) return current;
  const usage = incoming.prefs.usage ?? current.prefs.usage;
  return normalizeUiState({
    ...incoming,
    prefs: {
      sidebar: incoming.prefs.sidebar,
      panels: current.prefs.panels,
      ...(usage !== undefined ? { usage } : {}),
    },
    active_workspace_id: current.active_workspace_id,
    pinned_tabs: incoming.pinned_tabs ?? current.pinned_tabs ?? [],
    bot_order: incoming.bot_order ?? current.bot_order ?? [],
  });
}

/** Return the initial default `UiStateDocument` before any server state is saved. */
export function defaultUiStateDocument(): UiStateDocument {
  return {
    revision: 0,
    prefs: {
      sidebar: {
        ...DEFAULT_UI_PREFS.sidebar,
        host_filter: [...DEFAULT_UI_PREFS.sidebar.host_filter],
        collapsed: [...DEFAULT_UI_PREFS.sidebar.collapsed],
      },
      panels: { ...DEFAULT_UI_PREFS.panels },
      usage: {
        ...DEFAULT_USAGE_PREFS,
        hidden: [...DEFAULT_USAGE_PREFS.hidden],
        order: [...DEFAULT_USAGE_PREFS.order],
      },
    },
    active_workspace_id: null,
    pinned_tabs: [],
    bot_order: [],
  };
}
