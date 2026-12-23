import type { SidebarGroup, WorkspaceNode } from '../../sidebar/workspaceTreeModel';

/**
 * The lists a workspace can be moved within: a project's workspaces and each
 * one's worktrees, split into pinned and unpinned since pinned stay on top.
 */
export function workspaceSiblings(groups: readonly SidebarGroup[]): string[][] {
  const split = (nodes: readonly WorkspaceNode[]) =>
    [true, false].map((pinned) =>
      nodes.filter((n) => (n.workspace.pinned_at != null) === pinned).map((n) => n.workspace.id),
    );
  return groups.flatMap((group) => [
    ...split(group.workspaces),
    ...group.workspaces.flatMap((node) => split(node.children)),
    ...workspaceSiblings(group.children ?? []),
  ]).filter((ids) => ids.length > 0);
}
