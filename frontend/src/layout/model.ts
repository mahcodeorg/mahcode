// Pure tab & binary split-pane layout model matching `frontend/src/api/uiState.ts` (§5.3).

import type { LayoutNode, LayoutTab, TabGroup, TabKind, WorkspaceLayout } from '../api/uiState';
import { LAYOUT_LIMITS } from '../api/uiState';

export interface OpenTabInput {
  id: string;
  kind: TabKind;
  ref: string;
  title?: string;
  pinned?: boolean;
  createdAt?: number;
}

export function createEmptyLayout(groupId = 'group-1'): WorkspaceLayout {
  return {
    tabs: {},
    groups: {
      [groupId]: {
        id: groupId,
        tab_ids: [],
        active_tab_id: null,
        mru: [],
      },
    },
    root: { type: 'leaf', group_id: groupId },
    active_group_id: groupId,
  };
}

export function createDefaultSessionLayout(
  sessionId: string,
  tabId = `tab-${sessionId}`,
  groupId = 'group-1',
): WorkspaceLayout {
  const empty = createEmptyLayout(groupId);
  return openTab(empty, { id: tabId, kind: 'session', ref: sessionId }, groupId);
}

function clampRatio(ratio: number): number {
  return Math.max(LAYOUT_LIMITS.minRatio, Math.min(LAYOUT_LIMITS.maxRatio, ratio));
}

function promoteMru(mru: readonly string[], tabId: string): string[] {
  return [tabId, ...mru.filter((id) => id !== tabId)];
}

/** Find a tab's owning group id, if any. */
export function findTabGroup(layout: WorkspaceLayout, tabId: string): string | null {
  for (const [groupId, group] of Object.entries(layout.groups)) {
    if (group.tab_ids.includes(tabId)) {
      return groupId;
    }
  }
  return null;
}

/** Find an existing tab matching `(kind, ref)` across all groups. */
export function findTabByRef(
  layout: WorkspaceLayout,
  kind: TabKind,
  ref: string,
): { tabId: string; groupId: string } | null {
  for (const [groupId, group] of Object.entries(layout.groups)) {
    for (const tabId of group.tab_ids) {
      const tab = layout.tabs[tabId];
      if (tab && tab.kind === kind && tab.ref === ref) {
        return { tabId, groupId };
      }
    }
  }
  return null;
}

export function focusGroup(layout: WorkspaceLayout, groupId: string): WorkspaceLayout {
  if (!layout.groups[groupId] || layout.active_group_id === groupId) {
    return layout;
  }
  return { ...layout, active_group_id: groupId };
}

export function activateTab(
  layout: WorkspaceLayout,
  groupId: string,
  tabId: string,
): WorkspaceLayout {
  const group = layout.groups[groupId];
  if (!group || !group.tab_ids.includes(tabId)) {
    return layout;
  }
  return {
    ...layout,
    active_group_id: groupId,
    groups: {
      ...layout.groups,
      [groupId]: {
        ...group,
        active_tab_id: tabId,
        mru: promoteMru(group.mru, tabId),
      },
    },
  };
}

/**
 * Open a tab in `targetGroupId` (default: active group). If a tab with the same
 * `(kind, ref)` is already open, focuses it instead of duplicating.
 */
export function openTab(
  layout: WorkspaceLayout,
  input: OpenTabInput,
  targetGroupId?: string,
): WorkspaceLayout {
  const existing = findTabByRef(layout, input.kind, input.ref);
  if (existing) {
    return activateTab(layout, existing.groupId, existing.tabId);
  }
  const groupId = targetGroupId && layout.groups[targetGroupId]
    ? targetGroupId
    : layout.active_group_id;
  const group = layout.groups[groupId];
  if (!group) {
    return layout;
  }
  const tab: LayoutTab = {
    id: input.id,
    kind: input.kind,
    ref: input.ref,
    ...(input.title !== undefined ? { title: input.title } : {}),
    ...(input.pinned !== undefined ? { pinned: input.pinned } : {}),
    created_at: input.createdAt ?? Date.now(),
  };
  return {
    ...layout,
    active_group_id: groupId,
    tabs: { ...layout.tabs, [tab.id]: tab },
    groups: {
      ...layout.groups,
      [groupId]: {
        ...group,
        tab_ids: [...group.tab_ids, tab.id],
        active_tab_id: tab.id,
        mru: promoteMru(group.mru, tab.id),
      },
    },
  };
}

function removeGroupFromTree(node: LayoutNode, groupId: string): LayoutNode | null {
  if (node.type === 'leaf') {
    return node.group_id === groupId ? null : node;
  }
  const a = removeGroupFromTree(node.a, groupId);
  const b = removeGroupFromTree(node.b, groupId);
  if (!a) return b;
  if (!b) return a;
  if (a === node.a && b === node.b) return node;
  return { ...node, a, b };
}

function firstLeafGroupId(node: LayoutNode): string {
  return node.type === 'leaf' ? node.group_id : firstLeafGroupId(node.a);
}

/**
 * Close a tab, selecting the next MRU tab in that group. When the last tab of
 * a non-sole group closes, the empty group collapses out of the split tree.
 */
export function closeTab(layout: WorkspaceLayout, tabId: string): WorkspaceLayout {
  const groupId = findTabGroup(layout, tabId);
  if (!groupId) {
    return layout;
  }
  const group = layout.groups[groupId];
  if (!group) {
    return layout;
  }
  const nextTabIds = group.tab_ids.filter((id) => id !== tabId);
  const nextMru = group.mru.filter((id) => id !== tabId);
  const nextTabs = { ...layout.tabs };
  delete nextTabs[tabId];

  if (nextTabIds.length === 0 && Object.keys(layout.groups).length > 1) {
    const nextRoot = removeGroupFromTree(layout.root, groupId);
    if (nextRoot) {
      const nextGroups = { ...layout.groups };
      delete nextGroups[groupId];
      const activeGroupId =
        layout.active_group_id === groupId ? firstLeafGroupId(nextRoot) : layout.active_group_id;
      return {
        tabs: nextTabs,
        groups: nextGroups,
        root: nextRoot,
        active_group_id: activeGroupId,
      };
    }
  }

  const nextActive =
    group.active_tab_id === tabId ? (nextMru[0] ?? nextTabIds[0] ?? null) : group.active_tab_id;
  return {
    ...layout,
    tabs: nextTabs,
    groups: {
      ...layout.groups,
      [groupId]: {
        ...group,
        tab_ids: nextTabIds,
        active_tab_id: nextActive,
        mru: nextMru,
      },
    },
  };
}

/** Remove a group that holds no tabs (no-op for the sole group or a non-empty one). */
export function removeEmptyGroup(layout: WorkspaceLayout, groupId: string): WorkspaceLayout {
  const group = layout.groups[groupId];
  if (!group || group.tab_ids.length > 0 || Object.keys(layout.groups).length <= 1) return layout;
  const root = removeGroupFromTree(layout.root, groupId);
  if (!root) return layout;
  const groups = { ...layout.groups };
  delete groups[groupId];
  const active = layout.active_group_id === groupId ? firstLeafGroupId(root) : layout.active_group_id;
  return { ...layout, groups, root, active_group_id: active };
}

/** Move or reorder a tab into `targetGroupId` at optional `index`. */
export function moveTab(
  layout: WorkspaceLayout,
  tabId: string,
  targetGroupId: string,
  index?: number,
): WorkspaceLayout {
  const sourceGroupId = findTabGroup(layout, tabId);
  const targetGroup = layout.groups[targetGroupId];
  if (!sourceGroupId || !targetGroup) {
    return layout;
  }

  if (sourceGroupId === targetGroupId) {
    const without = targetGroup.tab_ids.filter((id) => id !== tabId);
    const insertAt = Math.max(0, Math.min(index ?? without.length, without.length));
    const reordered = [...without.slice(0, insertAt), tabId, ...without.slice(insertAt)];
    return {
      ...layout,
      groups: {
        ...layout.groups,
        [targetGroupId]: { ...targetGroup, tab_ids: reordered },
      },
    };
  }

  const source = layout.groups[sourceGroupId];
  if (!source) {
    return layout;
  }
  const nextSourceIds = source.tab_ids.filter((id) => id !== tabId);
  const nextSourceMru = source.mru.filter((id) => id !== tabId);
  const nextTargetWithout = targetGroup.tab_ids.filter((id) => id !== tabId);
  const insertAt = Math.max(
    0,
    Math.min(index ?? nextTargetWithout.length, nextTargetWithout.length),
  );
  const nextTargetIds = [
    ...nextTargetWithout.slice(0, insertAt),
    tabId,
    ...nextTargetWithout.slice(insertAt),
  ];

  let nextGroups: Record<string, TabGroup> = {
    ...layout.groups,
    [sourceGroupId]: {
      ...source,
      tab_ids: nextSourceIds,
      active_tab_id:
        source.active_tab_id === tabId
          ? (nextSourceMru[0] ?? nextSourceIds[0] ?? null)
          : source.active_tab_id,
      mru: nextSourceMru,
    },
    [targetGroupId]: {
      ...targetGroup,
      tab_ids: nextTargetIds,
      active_tab_id: tabId,
      mru: promoteMru(targetGroup.mru, tabId),
    },
  };
  let nextRoot = layout.root;
  if (nextSourceIds.length === 0) {
    const collapsed = removeGroupFromTree(layout.root, sourceGroupId);
    if (collapsed) {
      nextRoot = collapsed;
      const copy = { ...nextGroups };
      delete copy[sourceGroupId];
      nextGroups = copy;
    }
  }
  return {
    ...layout,
    groups: nextGroups,
    root: nextRoot,
    active_group_id: targetGroupId,
  };
}

function replaceLeafWithSplit(
  node: LayoutNode,
  targetGroupId: string,
  newGroupId: string,
  dir: 'row' | 'column',
  ratio: number,
  placeBefore: boolean,
): LayoutNode {
  if (node.type === 'leaf') {
    if (node.group_id !== targetGroupId) return node;
    const newLeaf: LayoutNode = { type: 'leaf', group_id: newGroupId };
    return {
      type: 'split',
      dir,
      ratio: clampRatio(ratio),
      a: placeBefore ? newLeaf : node,
      b: placeBefore ? node : newLeaf,
    };
  }
  const a = replaceLeafWithSplit(node.a, targetGroupId, newGroupId, dir, ratio, placeBefore);
  const b = replaceLeafWithSplit(node.b, targetGroupId, newGroupId, dir, ratio, placeBefore);
  if (a === node.a && b === node.b) return node;
  return { ...node, a, b };
}

/**
 * Split `targetGroupId` into two groups along `dir`, creating `newGroupId`.
 * Returns `layout` unchanged if `maxGroups` would be exceeded.
 */
export function splitGroup(
  layout: WorkspaceLayout,
  targetGroupId: string,
  newGroupId: string,
  dir: 'row' | 'column',
  opts?: { ratio?: number; placeBefore?: boolean },
): WorkspaceLayout {
  if (
    !layout.groups[targetGroupId] ||
    layout.groups[newGroupId] ||
    Object.keys(layout.groups).length >= LAYOUT_LIMITS.maxGroups
  ) {
    return layout;
  }
  const nextRoot = replaceLeafWithSplit(
    layout.root,
    targetGroupId,
    newGroupId,
    dir,
    opts?.ratio ?? 0.5,
    opts?.placeBefore ?? false,
  );
  return {
    ...layout,
    root: nextRoot,
    active_group_id: newGroupId,
    groups: {
      ...layout.groups,
      [newGroupId]: {
        id: newGroupId,
        tab_ids: [],
        active_tab_id: null,
        mru: [],
      },
    },
  };
}

/** Update the ratio of a split node identified by its binary path (`'a' | 'b'` steps). */
export function setSplitRatio(
  layout: WorkspaceLayout,
  path: readonly ('a' | 'b')[],
  ratio: number,
): WorkspaceLayout {
  const clamped = clampRatio(ratio);
  function update(node: LayoutNode, depth: number): LayoutNode {
    if (node.type !== 'split') return node;
    if (depth === path.length) {
      return { ...node, ratio: clamped };
    }
    const step = path[depth];
    return step === 'a'
      ? { ...node, a: update(node.a, depth + 1) }
      : { ...node, b: update(node.b, depth + 1) };
  }
  return { ...layout, root: update(layout.root, 0) };
}

/** Collect all leaf group IDs in visual (left-to-right, top-to-bottom) order. */
export function listLeafGroups(node: LayoutNode): string[] {
  if (node.type === 'leaf') return [node.group_id];
  return [...listLeafGroups(node.a), ...listLeafGroups(node.b)];
}

/** Groups touching the top-left and top-right corners of the split tree (where window controls go). */
export function topCornerGroups(node: LayoutNode): { left: string; right: string } {
  let left = node;
  while (left.type === 'split') left = left.a;
  let right = node;
  while (right.type === 'split') right = right.dir === 'row' ? right.b : right.a;
  return { left: left.group_id, right: right.group_id };
}
