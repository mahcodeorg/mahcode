// Pure state of one background host connection (a daemon that is configured
// but not the active one): its lists, status and how global events fold in.

import type { ProjectRecord, SessionRecord, SystemEvent } from '../api/types';
import type { HostInfo, WorkspaceRecord } from '../api/workspaces';
import type { ConnectionState } from '../api/ws';
import { applySessionListEvent } from '../session/sessionListEvents';
import { sessionPatchForEvent } from '../workspace/workspaceEvents';

export type HostStatus = 'idle' | 'connecting' | 'open' | 'error';

export interface HostSnapshot {
  status: HostStatus;
  error: string | null;
  info: HostInfo | null;
  projects: ProjectRecord[];
  workspaces: WorkspaceRecord[];
  sessions: SessionRecord[];
  /** Lists were loaded at least once. */
  loaded: boolean;
  /** An event referenced something unknown: the owner should re-fetch. */
  stale: boolean;
}

export const IDLE_HOST: HostSnapshot = {
  status: 'idle',
  error: null,
  info: null,
  projects: [],
  workspaces: [],
  sessions: [],
  loaded: false,
  stale: false,
};

export type HostAction =
  | { type: 'connecting' }
  | { type: 'reset' }
  | { type: 'info'; info: HostInfo }
  | { type: 'loaded'; projects: ProjectRecord[]; sessions: SessionRecord[]; workspaces: WorkspaceRecord[] }
  | { type: 'failed'; error: string }
  | { type: 'socket'; state: ConnectionState }
  | { type: 'event'; event: SystemEvent; nowIso: string };

const LIST_EVENTS = new Set<string>([
  'session_created',
  'session_renamed',
  'session_status_changed',
  'session_metadata_changed',
  'session_model_changed',
  'session_deleted',
  'session_migration_started',
  'session_migration_finished',
  'session_handoff_started',
  'session_handoff_finished',
]);

function applyEvent(state: HostSnapshot, event: SystemEvent, nowIso: string): HostSnapshot {
  let next = state;
  if (LIST_EVENTS.has(event.type)) {
    const update = applySessionListEvent(state.sessions, event, nowIso);
    next = { ...next, sessions: update.sessions, stale: next.stale || update.refresh };
  }
  const patch = sessionPatchForEvent(event);
  if (patch) {
    next = { ...next, sessions: next.sessions.map((s) => (s.id === patch.id ? { ...s, ...patch.fields } : s)) };
  }
  if (event.type === 'workspace_created' || event.type === 'workspace_updated') {
    const rest = next.workspaces.filter((w) => w.id !== event.workspace.id);
    next = { ...next, workspaces: [...rest, event.workspace] };
  } else if (event.type === 'workspace_deleted') {
    next = { ...next, workspaces: next.workspaces.filter((w) => w.id !== event.workspace_id) };
  }
  return next;
}

export function hostReducer(state: HostSnapshot, action: HostAction): HostSnapshot {
  switch (action.type) {
    case 'reset':
      return IDLE_HOST;
    case 'connecting':
      return { ...state, status: 'connecting', error: null };
    case 'info':
      return { ...state, info: action.info };
    case 'loaded':
      return {
        ...state,
        status: 'open',
        error: null,
        loaded: true,
        stale: false,
        projects: action.projects,
        sessions: action.sessions,
        workspaces: action.workspaces,
      };
    case 'failed':
      return { ...state, status: 'error', error: action.error };
    case 'socket':
      // A closed socket after a good load is a reconnect in flight, not a failure.
      if (action.state === 'open') return state.loaded ? { ...state, status: 'open' } : state;
      return state.status === 'idle' ? state : { ...state, status: state.status === 'error' ? 'error' : 'connecting' };
    case 'event':
      return applyEvent(state, action.event, action.nowIso);
  }
}
