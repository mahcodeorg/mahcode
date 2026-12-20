// Pure immutable workspace state store, reducer, and selectors.

import type { WorkspaceId, WorkspaceRecord } from '../api/workspaces';

export interface WorkspaceState {
  byId: Record<WorkspaceId, WorkspaceRecord>;
  activeId: WorkspaceId | null;
  loading: boolean;
  error: string | null;
}

export const initialWorkspaceState: WorkspaceState = {
  byId: {},
  activeId: null,
  loading: false,
  error: null,
};

export type WorkspaceAction =
  | { type: 'set'; workspaces: readonly WorkspaceRecord[] }
  | { type: 'upsert'; workspace: WorkspaceRecord }
  | { type: 'remove'; workspaceId: WorkspaceId }
  | { type: 'setLoading'; loading: boolean }
  | { type: 'setError'; error: string | null }
  | { type: 'setActive'; workspaceId: WorkspaceId | null };

export function workspaceReducer(state: WorkspaceState, action: WorkspaceAction): WorkspaceState {
  switch (action.type) {
    case 'set': {
      const byId: Record<WorkspaceId, WorkspaceRecord> = {};
      for (const workspace of action.workspaces) {
        byId[workspace.id] = workspace;
      }
      return { ...state, byId };
    }
    case 'upsert': {
      return {
        ...state,
        byId: { ...state.byId, [action.workspace.id]: action.workspace },
      };
    }
    case 'remove': {
      if (!(action.workspaceId in state.byId)) return state;
      const byId: Record<WorkspaceId, WorkspaceRecord> = { ...state.byId };
      delete byId[action.workspaceId];
      const activeId = state.activeId === action.workspaceId ? null : state.activeId;
      return { ...state, byId, activeId };
    }
    case 'setLoading': {
      return state.loading === action.loading ? state : { ...state, loading: action.loading };
    }
    case 'setError': {
      return state.error === action.error ? state : { ...state, error: action.error };
    }
    case 'setActive': {
      return state.activeId === action.workspaceId
        ? state
        : { ...state, activeId: action.workspaceId };
    }
  }
}

export function selectWorkspacesForProject(
  state: WorkspaceState,
  projectId: string,
): WorkspaceRecord[] {
  return Object.values(state.byId).filter((ws) => ws.project_id === projectId);
}

export function selectWorkspaceById(
  state: WorkspaceState,
  workspaceId: WorkspaceId | null,
): WorkspaceRecord | null {
  if (workspaceId === null) return null;
  return state.byId[workspaceId] ?? null;
}
