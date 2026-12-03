// Removing a project from the sidebar.
//
// The daemon's `sessions.project_id` cascades on project deletion, so a
// project cannot be unregistered while keeping its sessions. `DELETE
// /api/projects/{id}` therefore deletes every session tree in the project
// (transcripts included) and then the registration; it answers 409 without
// deleting anything while one of those sessions is busy. Files in the
// project directory are never touched.

import { ApiError } from '../api/errors';
import type { ProjectRecord, SessionRecord } from '../api/types';
import { isAttachedSession } from './sidebarModel';

export interface ProjectSessionStats {
  /** Top-level sessions (subagent children are counted with their parent). */
  sessions: number;
  /** Sessions in the project (any depth) currently running. */
  running: number;
}

export function projectSessionStats(sessions: readonly SessionRecord[], projectId: string): ProjectSessionStats {
  const sessionIds = new Set(sessions.map((s) => s.id));
  let count = 0;
  let running = 0;
  for (const session of sessions) {
    if (session.project_id !== projectId) continue;
    if (!session.parent_session_id && !isAttachedSession(session, sessionIds)) count += 1;
    if (session.status === 'running') running += 1;
  }
  return { sessions: count, running };
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

/** Confirmation copy explaining exactly what removal does. */
export function removeProjectMessage(project: ProjectRecord, stats: ProjectSessionStats): string {
  const files = project.path ? ` Files in ${project.path} are not touched.` : '';
  if (stats.sessions === 0) return `Remove '${project.name}' from mahcode? It has no sessions.${files}`;
  return `Remove '${project.name}' from mahcode? This permanently deletes its ${plural(stats.sessions, 'session')}, including subagent history.${files}`;
}

export interface RemoveProjectDeps {
  deleteProject: (id: string) => Promise<{ id: string; deleted_sessions?: string[] } | undefined>;
  /** Drop a session from local state. */
  removeSession: (id: string) => void;
  /** Re-fetch projects and sessions. */
  refresh: () => void;
  /** Called when the open session was deleted with the project. */
  onActiveDeleted: () => void;
  activeId: string | null;
  notify: (message: string, kind?: 'info' | 'error') => void;
}

/** Delete `project` on the daemon and reconcile local state. Resolves true on success. */
export async function removeProject(project: ProjectRecord, deps: RemoveProjectDeps): Promise<boolean> {
  try {
    const result = await deps.deleteProject(project.id);
    const deleted = result?.deleted_sessions ?? [];
    for (const id of deleted) deps.removeSession(id);
    if (deps.activeId && deleted.includes(deps.activeId)) deps.onActiveDeleted();
    deps.refresh();
    deps.notify(`Removed ${project.name}`, 'info');
    return true;
  } catch (error) {
    const status = error instanceof ApiError ? error.status : 0;
    if (status === 404) {
      // Already gone (removed from another client): just resync.
      deps.refresh();
      return true;
    }
    if (status === 409) {
      deps.notify(`A session in ${project.name} is still running. Stop it, then remove the project.`, 'error');
    } else if (status === 405) {
      deps.notify('This server cannot remove projects yet; update the mahcode daemon.', 'error');
    } else {
      deps.notify(`Could not remove project: ${(error as Error).message}`, 'error');
    }
    return false;
  }
}
