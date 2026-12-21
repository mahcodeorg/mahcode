// Which workspace's layout the shell shows. The layout is anchored to the synced
// active workspace; focusing a session from another workspace that was opened as a
// tab inside that layout (e.g. a worker split next to its coordinator) must not
// swap the layout away.

export function resolveLayoutWorkspaceId(
  anchor: string | null,
  active: { id: string; workspace_id?: string | null } | null,
  anchorLayoutSessionIds: Iterable<string>,
): string | null {
  const own = active?.workspace_id ?? null;
  if (!active || !anchor || !own || own === anchor) return anchor ?? own;
  return new Set(anchorLayoutSessionIds).has(active.id) ? anchor : own;
}
