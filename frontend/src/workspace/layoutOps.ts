// Pure layout operations behind the workspace tab/split shell (§5.3, §8).
// Each op is `layout -> layout` with every id fixed up front, so it can be
// replayed on a newer server layout when a sync write conflicts (409 rebase).

import type { TabKind, WorkspaceLayout } from '../api/uiState';
import {
  activateTab,
  closeTab,
  findTabByRef,
  focusGroup,
  listLeafGroups,
  moveTab,
  openTab,
  removeEmptyGroup,
  splitGroup,
} from '../layout/model';

export type LayoutOp = (layout: WorkspaceLayout) => WorkspaceLayout;
export type SplitDir = 'row' | 'column';

export interface ClosedTab {
  kind: 'session';
  ref: string;
}

export interface NewIds {
  tabId: string;
  groupId: string;
}

/** The group tab layout shows `layout.active_group_id`'s active tab, when it is a session. */
export function focusedSessionId(layout: WorkspaceLayout | null): string | null {
  if (!layout) return null;
  const group = layout.groups[layout.active_group_id];
  const tab = group?.active_tab_id ? layout.tabs[group.active_tab_id] : undefined;
  return tab?.kind === 'session' ? tab.ref : null;
}

/** The kind of the focused group's active tab, if any. */
export function focusedTabKind(layout: WorkspaceLayout | null): TabKind | null {
  if (!layout) return null;
  const group = layout.groups[layout.active_group_id];
  const tab = group?.active_tab_id ? layout.tabs[group.active_tab_id] : undefined;
  return tab?.kind ?? null;
}

export function tabCount(layout: WorkspaceLayout | null): number {
  return layout ? Object.keys(layout.tabs).length : 0;
}

/** True when a workspace layout can render the desktop tab shell (even when only pinned tabs remain). */
export function hasTabShell(layout: WorkspaceLayout | null, pinnedCount = 0): boolean {
  return layout !== null && (tabCount(layout) > 0 || pinnedCount > 0);
}

export function sessionRefs(layout: WorkspaceLayout): string[] {
  return Object.values(layout.tabs)
    .filter((t) => t.kind === 'session')
    .map((t) => t.ref);
}

/**
 * Open a session: focus its tab when it already exists anywhere, else add it to
 * `groupId` (default the focused group) or, with `split`, to a new group on the right.
 */
export function openSessionOp(sessionId: string, ids: NewIds, opts: { split?: boolean; groupId?: string } = {}): LayoutOp {
  return (layout) => {
    if (findTabByRef(layout, 'session', sessionId)) return openTab(layout, { id: ids.tabId, kind: 'session', ref: sessionId });
    const input = { id: ids.tabId, kind: 'session' as const, ref: sessionId };
    if (opts.split) {
      const split = splitGroup(layout, layout.active_group_id, ids.groupId, 'row');
      if (split !== layout) return openTab(split, input, ids.groupId);
    }
    return openTab(layout, input, opts.groupId);
  };
}

/**
 * Open a session in the single preview slot: focus it if already open anywhere,
 * otherwise replace the existing unpinned session tab in the target group in place
 * instead of piling up tabs. Explicit `split: true` still opens a new split pane.
 */
export function replacePreviewSessionOp(
  sessionId: string,
  ids: NewIds,
  opts: { split?: boolean; groupId?: string; pinnedSessionIds?: ReadonlySet<string> } = {},
): LayoutOp {
  if (opts.split) return openSessionOp(sessionId, ids, opts);
  return (layout) => {
    const existing = findTabByRef(layout, 'session', sessionId);
    if (existing) return activateTab(layout, existing.groupId, existing.tabId);
    const groupId = opts.groupId && layout.groups[opts.groupId] ? opts.groupId : layout.active_group_id;
    const group = layout.groups[groupId];
    if (!group) return layout;

    const isPinnedSession = (tab: WorkspaceLayout['tabs'][string] | undefined) =>
      Boolean(tab && tab.kind === 'session' && (tab.pinned || opts.pinnedSessionIds?.has(tab.ref)));

    // Pick the preview tab to replace: prefer the active tab if it is an unpinned session,
    // otherwise the last unpinned session tab in this group. Never overwrite a pinned session tab.
    const activeTab = group.active_tab_id ? layout.tabs[group.active_tab_id] : undefined;
    const replaceId =
      activeTab && activeTab.kind === 'session' && !isPinnedSession(activeTab)
        ? activeTab.id
        : [...group.tab_ids].reverse().find((tid) => {
            const t = layout.tabs[tid];
            return t && t.kind === 'session' && !isPinnedSession(t);
          });

    if (!replaceId) {
      return openTab(layout, { id: ids.tabId, kind: 'session', ref: sessionId }, groupId);
    }

    const oldTab = layout.tabs[replaceId];
    const nextTabs = {
      ...layout.tabs,
      [replaceId]: {
        ...oldTab,
        id: replaceId,
        kind: 'session' as const,
        ref: sessionId,
        title: undefined,
        pinned: false,
        created_at: Date.now(),
      },
    };
    return {
      ...layout,
      active_group_id: groupId,
      tabs: nextTabs,
      groups: {
        ...layout.groups,
        [groupId]: {
          ...group,
          active_tab_id: replaceId,
          mru: [replaceId, ...group.mru.filter((id) => id !== replaceId)],
        },
      },
    };
  };
}

/** Open a terminal as its own tab in the focused group (or `groupId`) and focus it. */
export function openTerminalOp(terminalId: string, ids: NewIds, opts: { title?: string; groupId?: string } = {}): LayoutOp {
  return (layout) => {
    if (findTabByRef(layout, 'terminal', terminalId)) return openTab(layout, { id: ids.tabId, kind: 'terminal', ref: terminalId });
    return openTab(layout, { id: ids.tabId, kind: 'terminal', ref: terminalId, title: opts.title }, opts.groupId);
  };
}

/** Open (or focus if already open) a built-in panel/view tab (`memories` or `automations`). */
export function openViewTabOp(
  kind: 'memories' | 'automations',
  ids: NewIds,
  opts: { title?: string; groupId?: string } = {},
): LayoutOp {
  return (layout) => {
    const existing = findTabByRef(layout, kind, kind);
    if (existing) return activateTab(layout, existing.groupId, existing.tabId);
    const defaultTitle = kind === 'memories' ? 'Memories' : 'Automations';
    return openTab(
      layout,
      { id: ids.tabId, kind, ref: kind, title: opts.title ?? defaultTitle },
      opts.groupId,
    );
  };
}

/** Split the focused group into a new empty, focused group. */
export function splitFocusedOp(dir: SplitDir, groupId: string): LayoutOp {
  return (layout) => splitGroup(layout, layout.active_group_id, groupId, dir);
}

/** Move a tab into a fresh group split off its own group (needs a sibling tab to stay behind). */
export function splitTabOp(tabId: string, dir: SplitDir, groupId: string): LayoutOp {
  return (layout) => {
    const source = Object.values(layout.groups).find((g) => g.tab_ids.includes(tabId));
    if (!source || source.tab_ids.length < 2) return layout;
    const split = splitGroup(layout, source.id, groupId, dir);
    return split === layout ? layout : moveTab(split, tabId, groupId);
  };
}

/** Close the focused group's active tab, or drop the focused group when it is empty. */
export function closeFocusedOp(): LayoutOp {
  return (layout) => {
    const group = layout.groups[layout.active_group_id];
    if (!group) return layout;
    return group.active_tab_id ? closeTab(layout, group.active_tab_id) : removeEmptyGroup(layout, group.id);
  };
}

/** Close every tab of a session (the session was deleted). */
export function closeSessionOp(sessionId: string): LayoutOp {
  return (layout) => {
    let next = layout;
    for (const tab of Object.values(layout.tabs)) {
      if (tab.kind === 'session' && tab.ref === sessionId) next = closeTab(next, tab.id);
    }
    return next;
  };
}

export function cycleGroupOp(delta: 1 | -1): LayoutOp {
  return (layout) => {
    const order = listLeafGroups(layout.root);
    const at = order.indexOf(layout.active_group_id);
    const next = order[(at + delta + order.length) % order.length];
    return next ? focusGroup(layout, next) : layout;
  };
}

export function cycleTabOp(delta: 1 | -1): LayoutOp {
  return (layout) => {
    const group = layout.groups[layout.active_group_id];
    if (!group || group.tab_ids.length < 2) return layout;
    const at = group.active_tab_id ? group.tab_ids.indexOf(group.active_tab_id) : -1;
    const next = group.tab_ids[(at + delta + group.tab_ids.length) % group.tab_ids.length];
    return next ? activateTab(layout, group.id, next) : layout;
  };
}

/** The tab to remember for "reopen closed tab", if `tabId` is a session tab. */
export function closedTabOf(layout: WorkspaceLayout, tabId: string): ClosedTab | null {
  const tab = layout.tabs[tabId];
  return tab?.kind === 'session' ? { kind: 'session', ref: tab.ref } : null;
}
