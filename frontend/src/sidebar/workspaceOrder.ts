// The user's order of workspaces (`sort_order`) and how a move changes it.

import type { WorkspaceRecord } from '../api/workspaces';
import { applyMove, type OrderMove } from './order';

export const WORKSPACE_DRAG_TYPE = 'application/x-mahcode-workspace-id';

/** Newest first; the id settles ties, so equal timestamps never swap. */
export function newestFirst(
  a: { created_at: string; id: string },
  b: { created_at: string; id: string },
): number {
  return b.created_at.localeCompare(a.created_at) || a.id.localeCompare(b.id);
}

/** Never-arranged workspaces first (newest on top), then the user's order. */
export function compareArranged(a: WorkspaceRecord, b: WorkspaceRecord): number {
  const ao = a.sort_order ?? -1;
  const bo = b.sort_order ?? -1;
  return ao - bo || newestFirst(a, b);
}

/** Pinned workspaces stay on top under every sort. */
export function comparePinned(a: WorkspaceRecord, b: WorkspaceRecord): number {
  return Number(a.pinned_at == null) - Number(b.pinned_at == null);
}

/**
 * The `sort_order` writes for one move. `all` is every workspace of the project,
 * hidden ones too, so they keep their places.
 */
export function planWorkspaceMove(
  all: readonly WorkspaceRecord[],
  move: OrderMove,
): { id: string; sort_order: number }[] {
  const current = [...all].sort((a, b) => comparePinned(a, b) || compareArranged(a, b));
  const byId = new Map(current.map((w) => [w.id, w]));
  return applyMove(current.map((w) => w.id), move).flatMap((id, index) =>
    byId.get(id)?.sort_order === index ? [] : [{ id, sort_order: index }],
  );
}
