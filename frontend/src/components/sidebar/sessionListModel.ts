// Pure helpers for the sidebar's session lists: show more/less and the
// single- versus multi-workspace layout decision.

import type { SidebarGroup, WorkspaceNode } from '../../sidebar/workspaceTreeModel';

export const DEFAULT_VISIBLE_SESSIONS = 3;
export const SHOW_LESS_LABEL = 'Show less';

export function showMoreLabel(hiddenCount: number): string {
  return `Show ${hiddenCount} more`;
}

/** Key in the synced `collapsed` set marking a workspace's session list as expanded. */
export function expandedKey(workspaceId: string): string {
  return `more:${workspaceId}`;
}

export interface VisibleSessions<T> {
  visible: readonly T[];
  hiddenCount: number;
  /** An expanded list longer than the default shows a "Show less" control. */
  canCollapse: boolean;
}

/** The first `limit` items, plus any later one `keep` insists on, in list order. */
export function splitVisible<T>(
  ordered: readonly T[],
  expanded: boolean,
  keep?: (item: T) => boolean,
  limit = DEFAULT_VISIBLE_SESSIONS,
): VisibleSessions<T> {
  const collapsed = ordered.filter((item, index) => index < limit || keep?.(item));
  const visible = expanded ? ordered : collapsed;
  return { visible, hiddenCount: ordered.length - visible.length, canCollapse: expanded && collapsed.length < ordered.length };
}

/**
 * The workspace a project header absorbs (branch shown inline, no workspace
 * header of its own): a project with exactly one primary workspace. Anything
 * else lists its workspaces as sub-headers.
 */
export function inlineWorkspace(group: SidebarGroup): WorkspaceNode | null {
  if (!group.project || group.workspaces.length !== 1) return null;
  const only = group.workspaces[0];
  return only?.workspace.kind === 'primary' ? only : null;
}
