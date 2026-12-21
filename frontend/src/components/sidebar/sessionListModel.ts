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

export function splitVisible<T>(ordered: readonly T[], expanded: boolean, limit = DEFAULT_VISIBLE_SESSIONS): VisibleSessions<T> {
  const visible = expanded ? ordered : ordered.slice(0, limit);
  return { visible, hiddenCount: Math.max(0, ordered.length - visible.length), canCollapse: expanded && ordered.length > limit };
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
