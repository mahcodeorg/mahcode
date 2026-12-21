// Pure planning for dragging project groups in the sidebar: reorder between
// top-level groups, nest onto another header, or un-nest back to top level.

import type { ProjectOrderChange } from '../components/sidebar/sidebarActions';
import type { SidebarGroup } from './workspaceTreeModel';

/** MIME-ish dataTransfer type carrying the dragged project id. */
export const PROJECT_DRAG_TYPE = 'application/x-mahcode-project-id';

export type ProjectDropMode = 'before' | 'after' | 'nest';

/** Where on a header a drop lands: top/bottom quarters reorder, the middle nests. */
export function dropModeFromOffset(offsetY: number, height: number, canNest: boolean): ProjectDropMode {
  if (height <= 0) return 'before';
  const ratio = offsetY / height;
  if (canNest && ratio >= 0.25 && ratio <= 0.75) return 'nest';
  return ratio < 0.5 ? 'before' : 'after';
}

function findProject(groups: readonly SidebarGroup[], id: string): { group: SidebarGroup; nested: boolean } | null {
  for (const group of groups) {
    if (group.project?.id === id) return { group, nested: false };
    const child = group.children?.find((c) => c.project?.id === id);
    if (child) return { group: child, nested: true };
  }
  return null;
}

/** A project can accept a nested child only when it is top-level. */
export function canNestInto(groups: readonly SidebarGroup[], draggedId: string, targetId: string): boolean {
  if (draggedId === targetId) return false;
  const dragged = findProject(groups, draggedId);
  const target = findProject(groups, targetId);
  if (!dragged || !target || target.nested) return false;
  // A project that owns sub-projects stays top-level (one level only).
  if (dragged.group.children && dragged.group.children.length > 0) return false;
  return dragged.group.project?.parent_project_id !== targetId;
}

/**
 * Changes needed for dropping `draggedId` on `targetId`. Returns `[]` for a
 * no-op or an invalid drop. Reordering renumbers the visible top-level groups
 * 0..n so the saved order matches what the user sees.
 */
export function planProjectDrop(
  groups: readonly SidebarGroup[],
  draggedId: string,
  targetId: string,
  mode: ProjectDropMode,
): ProjectOrderChange[] {
  if (draggedId === targetId) return [];
  const dragged = findProject(groups, draggedId);
  const target = findProject(groups, targetId);
  if (!dragged?.group.project || !target?.group.project) return [];

  if (mode === 'nest') {
    return canNestInto(groups, draggedId, targetId) ? [{ id: draggedId, fields: { parent_project_id: targetId } }] : [];
  }

  // Dropping beside a nested header means "next to its parent" at top level.
  const anchorId = target.nested ? (target.group.project.parent_project_id ?? targetId) : targetId;
  if (anchorId === draggedId) return [];
  const order = groups.map((g) => g.project?.id).filter((id): id is string => id != null && id !== draggedId);
  const at = order.indexOf(anchorId);
  if (at < 0) return [];
  order.splice(mode === 'before' ? at : at + 1, 0, draggedId);

  const changes: ProjectOrderChange[] = [];
  order.forEach((id, index) => {
    const group = findProject(groups, id)?.group;
    const current = group?.project?.sort_order ?? null;
    const fields: ProjectOrderChange['fields'] = {};
    if (current !== index) fields.sort_order = index;
    if (id === draggedId && dragged.nested) fields.parent_project_id = null;
    if (Object.keys(fields).length > 0) changes.push({ id, fields });
  });
  return changes;
}
