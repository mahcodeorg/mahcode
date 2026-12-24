// TypeScript contract for E0a §4.7 UI state sync (thin client) and the
// per-workspace tab/split layout of §5.3. The daemon stores these documents and
// pushes changes to every device; clients hold no durable UI state of their own.
// Pure types, constants, and route path builders (no fetch code).

import type { WorkspaceId } from './workspaces';
import { DEFAULT_USAGE_PREFS, type UsagePrefs } from './usage';

// ---------------------------------------------------------------------------
// Global UI state: `GET/PUT /api/ui-state`
// ---------------------------------------------------------------------------

export type SidebarView = 'projects' | 'bots' | 'personal';
export type SidebarGroupBy = 'project' | 'status' | 'none';
export type SidebarSort = 'recent' | 'name' | 'manual';
export type SidebarSessionFilter = 'all' | 'active' | 'unread';
export type RightPanelTab = 'changes' | 'checks' | 'notes';

/** Sidebar options menu (§5.2). */
export interface SidebarPrefs {
  /** Top-level sidebar view; absent/undefined is treated as `'projects'`. */
  view?: SidebarView;
  group_by: SidebarGroupBy;
  sort: SidebarSort;
  filter: SidebarSessionFilter;
  show_archived: boolean;
  show_external_worktrees: boolean;
  /** Show a primary workspace that has no sessions. */
  show_empty_primary: boolean;
  show_models: boolean;
  /** Host ids shown when ≥2 hosts are connected; empty = all. */
  host_filter: string[];
  /** Collapsed tree nodes: `host:<id>`, `project:<id>`, `workspace:<id>` (expanded "+N more" uses `more:<id>`). */
  collapsed: string[];
}

/** Panels around the main area (§5.1, §7). */
export interface PanelPrefs {
  sidebar_open: boolean;
  /** Desktop sidebar width in px (phones keep their own, not synced). */
  sidebar_width: number;
  right_panel_open: boolean;
  right_panel_tab: RightPanelTab;
  right_panel_width: number;
  status_bar_visible: boolean;
  /** Status-bar items the user hid (ids from `STATUS_BAR_ITEMS`); absent = all shown. */
  status_bar_hidden?: string[];
}

export interface UiPrefs {
  sidebar: SidebarPrefs;
  panels: PanelPrefs;
  usage?: UsagePrefs;
}

/** `GET /api/ui-state` */
export interface UiStateDocument {
  /** Monotonic, starts at 0 for a daemon that never stored UI state. */
  revision: number;
  prefs: UiPrefs;
  /** Synced so the phone opens where the desktop is. */
  active_workspace_id: WorkspaceId | null;
  /** Ordered server-synced pinned tabs shared across all devices. */
  pinned_tabs?: PinnedTabItem[];
  /** Bot ids as arranged in the Bots view; unlisted bots follow in creation order. */
  bot_order?: string[];
}

/**
 * `PUT /api/ui-state`. `patch` merges one level deep: each key of
 * `prefs.sidebar` / `prefs.panels` replaces the stored value (arrays are
 * replaced, not merged). Stale `base_revision` → 409 `revision_conflict`.
 */
export interface PutUiStateRequest {
  base_revision: number;
  patch: {
    prefs?: {
      sidebar?: Partial<SidebarPrefs>;
      panels?: Partial<PanelPrefs>;
      usage?: Partial<UsagePrefs>;
    };
    active_workspace_id?: WorkspaceId | null;
    pinned_tabs?: PinnedTabItem[];
    bot_order?: string[];
  };
}

export const DEFAULT_UI_PREFS: UiPrefs = {
  sidebar: {
    view: 'projects',
    group_by: 'project',
    sort: 'manual',
    filter: 'all',
    show_archived: false,
    show_external_worktrees: false,
    show_empty_primary: true,
    show_models: true,
    host_filter: [],
    collapsed: [],
  },
  panels: {
    sidebar_open: true,
    sidebar_width: 420,
    right_panel_open: false,
    right_panel_tab: 'changes',
    right_panel_width: 420,
    status_bar_visible: true,
  },
  usage: {
    ...DEFAULT_USAGE_PREFS,
    hidden: [...DEFAULT_USAGE_PREFS.hidden],
    order: [...DEFAULT_USAGE_PREFS.order],
  },
};

// ---------------------------------------------------------------------------
// Workspace layout: `GET/PUT /api/workspaces/{id}/layout` (§5.3)
// ---------------------------------------------------------------------------

export type TabKind = 'session' | 'terminal' | 'diff' | 'file' | 'memories' | 'automations';

export const PINNED_TABS_MAX_ITEMS = 50;
/** Daemon limit on `bot_order`. */
export const BOT_ORDER_MAX_ITEMS = 512;

/** A single server-synced pinned tab item shared across desktop, web, and phone. */
export interface PinnedTabItem {
  id: string;
  kind: TabKind;
  /** Session id, terminal id, repo-relative path, or view key (`memories`, `automations`). */
  ref: string;
  /** Optional display label override; sessions derive live titles when available. */
  title?: string;
  /** Owning workspace id (used to switch context when opening cross-workspace tabs). */
  workspace_id?: string;
  /** Owning project id (used for subtle project badges/tooltips). */
  project_id?: string;
}

export interface LayoutTab {
  id: string;
  kind: TabKind;
  /** Session id, terminal id, or repo-relative path (diff/file). */
  ref: string;
  /** User override; absent → derive (session title, file name, ...). */
  title?: string;
  pinned?: boolean;
  /** Unix epoch milliseconds. */
  created_at: number;
}

export interface TabGroup {
  id: string;
  /** Tab order in the strip. */
  tab_ids: string[];
  active_tab_id: string | null;
  /** Most recently used first; used to pick the next tab on close. */
  mru: string[];
}

export type LayoutNode =
  | { type: 'leaf'; group_id: string }
  | { type: 'split'; dir: 'row' | 'column'; ratio: number; a: LayoutNode; b: LayoutNode };

export interface WorkspaceLayout {
  tabs: Record<string, LayoutTab>;
  groups: Record<string, TabGroup>;
  root: LayoutNode;
  active_group_id: string;
}

/**
 * `GET /api/workspaces/{id}/layout`. `layout: null` with `revision: 0` when
 * nothing was saved; the client builds the default (one group with the most
 * recent session) and saves it with `base_revision: 0`.
 */
export interface LayoutDocument {
  workspace_id: WorkspaceId;
  revision: number;
  layout: WorkspaceLayout | null;
}

/** `PUT /api/workspaces/{id}/layout` (whole document, last writer wins). */
export interface PutLayoutRequest {
  base_revision: number;
  layout: WorkspaceLayout;
}

/** Server-side validation limits for `PUT .../layout` (422 `invalid_layout`). */
export const LAYOUT_LIMITS = {
  maxBytes: 64 * 1024,
  maxGroups: 16,
  maxTabs: 200,
  minRatio: 0.1,
  maxRatio: 0.9,
} as const;

// ---------------------------------------------------------------------------
// Sync behaviour
// ---------------------------------------------------------------------------

/** Client debounce for writes (ratio drags only send on drag end). */
export const UI_SYNC_DEBOUNCE_MS = 300;
/** Events carry the full document inline when it serializes under this size. */
export const UI_SYNC_INLINE_MAX_BYTES = 32 * 1024;

/** 409 body for a stale `base_revision`: rebase the pending op on `current`, retry once. */
export interface RevisionConflictBody<T> {
  error: 'revision_conflict';
  current: T;
}

export type UiStateErrorCode =
  | 'revision_conflict' // HTTP 409
  | 'workspace_not_found' // HTTP 404
  | 'invalid_layout' // HTTP 422 (dangling group/tab ids, ratio or size limits)
  | 'invalid_ui_state'; // HTTP 422 (unknown keys or wrong value types)

/**
 * Events (members of `SystemEvent`, broadcast to every client). Clients skip
 * events whose `revision` is not newer than what they hold (their own echo).
 * When the inline document is absent, refetch.
 */
export type UiStateEvent =
  | { type: 'ui_state_changed'; revision: number; state?: UiStateDocument }
  | {
      type: 'workspace_layout_changed';
      workspace_id: WorkspaceId;
      revision: number;
      layout?: WorkspaceLayout | null;
    };

export const uiStateRoutes = {
  uiState: (): string => '/api/ui-state',
  layout: (workspaceId: WorkspaceId): string =>
    `/api/workspaces/${encodeURIComponent(workspaceId)}/layout`,
} as const;
