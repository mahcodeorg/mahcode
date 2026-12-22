// Pure application of workspace-related WebSocket events (§4.1, §4.6) to the
// workspace store and the cached session list, so it is testable without a socket.

import type { SessionRecord, SystemEvent } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import { workspaceReducer, type WorkspaceAction, type WorkspaceState } from '../store/workspaces';

/** Fold a `workspace_*` event into the workspace store; other events leave it untouched. */
export function applyWorkspaceEvent(state: WorkspaceState, event: SystemEvent): WorkspaceState {
  switch (event.type) {
    case 'workspace_created':
    case 'workspace_updated':
      return workspaceReducer(state, { type: 'upsert', workspace: event.workspace });
    case 'workspace_deleted':
      return workspaceReducer(state, { type: 'remove', workspaceId: event.workspace_id });
    default:
      return state;
  }
}

export interface SessionPatch {
  id: string;
  fields: Partial<SessionRecord>;
}

/** Session fields changed by attention, read-state and move events (status events are handled by the list reducer). */
export function sessionPatchForEvent(event: SystemEvent): SessionPatch | null {
  switch (event.type) {
    case 'session_attention_changed':
      return { id: event.session_id, fields: { attention: event.attention } };
    case 'session_read_changed':
      return {
        id: event.session_id,
        fields: {
          last_read_at: event.last_read_at,
          unread: event.unread,
          // Only an explicit mark clears last_read_at; unread with a timestamp is
          // a turn that finished while the read was being saved.
          marked_unread: event.unread && event.last_read_at === null,
        },
      };
    case 'session_metadata_changed':
      return event.workspace_id === undefined ? null : { id: event.session_id, fields: { workspace_id: event.workspace_id } };
    default:
      return null;
  }
}

/**
 * Merge per-project workspace listings into the previous list. A project whose
 * request failed (`null`) keeps its previous rows; a project that is gone is dropped.
 */
export function mergeWorkspaceLists(
  previous: readonly WorkspaceRecord[],
  loaded: ReadonlyMap<string, readonly WorkspaceRecord[] | null>,
): WorkspaceRecord[] {
  const out: WorkspaceRecord[] = [];
  for (const [projectId, rows] of loaded) {
    if (rows) out.push(...rows);
    else out.push(...previous.filter((w) => w.project_id === projectId));
  }
  return out;
}

export type TreeAction = WorkspaceAction | { type: 'apply'; event: SystemEvent };

/** Workspace store reducer extended with live-event application. */
export function treeReducer(state: WorkspaceState, action: TreeAction): WorkspaceState {
  return action.type === 'apply' ? applyWorkspaceEvent(state, action.event) : workspaceReducer(state, action);
}
