// Workspaces for every project of the active server, kept in the
// `store/workspaces` reducer and updated live by `workspace_*` events. The same
// events also patch session attention / read state / workspace membership so
// sidebar status rollups follow without a reload.

import { useCallback, useEffect, useMemo, useReducer, useRef } from 'react';
import type { ApiClient } from '../api/http';
import type { ProjectRecord, SessionRecord } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import { listWorkspaces } from '../api/workspacesHttp';
import type { MahcodeSocket } from '../api/ws';
import { initialWorkspaceState } from '../store/workspaces';
import { mergeWorkspaceLists, sessionPatchForEvent, treeReducer } from './workspaceEvents';

export interface WorkspaceTree {
  workspaces: WorkspaceRecord[];
  loading: boolean;
  error: string | null;
  refresh: () => void;
  upsert: (workspace: WorkspaceRecord) => void;
}

export function useWorkspaceTree(
  api: ApiClient,
  socket: MahcodeSocket,
  projects: readonly ProjectRecord[],
  patchSession: (id: string, fields: Partial<SessionRecord>) => void,
): WorkspaceTree {
  const [state, dispatch] = useReducer(treeReducer, { ...initialWorkspaceState, loading: true });
  const workspacesRef = useRef<WorkspaceRecord[]>([]);
  const workspaces = useMemo(() => Object.values(state.byId), [state.byId]);
  workspacesRef.current = workspaces;
  const projectKey = projects.map((p) => p.id).join(',');
  const projectIds = useRef<string[]>([]);
  projectIds.current = projects.map((p) => p.id);

  const refresh = useCallback(() => {
    const ids = projectIds.current;
    if (ids.length === 0) {
      dispatch({ type: 'set', workspaces: [] });
      dispatch({ type: 'setLoading', loading: false });
      return;
    }
    const client = api.workspaceClient();
    void Promise.allSettled(
      ids.map((id) => listWorkspaces(client, id, { include_external: true, include_archived: true })),
    ).then((results) => {
      const loaded = new Map<string, WorkspaceRecord[] | null>();
      let failure: string | null = null;
      results.forEach((result, index) => {
        const id = ids[index]!;
        if (result.status === 'fulfilled') loaded.set(id, result.value);
        else {
          loaded.set(id, null);
          failure = (result.reason as Error).message;
        }
      });
      dispatch({ type: 'set', workspaces: mergeWorkspaceLists(workspacesRef.current, loaded) });
      dispatch({ type: 'setError', error: results.every((r) => r.status === 'rejected') ? failure : null });
      dispatch({ type: 'setLoading', loading: false });
    });
  }, [api]);

  useEffect(refresh, [refresh, projectKey]);

  useEffect(() => {
    const offMessage = socket.onMessage((message) => {
      if (message.kind !== 'event') return;
      dispatch({ type: 'apply', event: message });
      const patch = sessionPatchForEvent(message);
      if (patch) patchSession(patch.id, patch.fields);
    });
    let first = true;
    const offState = socket.onState((connection) => {
      if (connection === 'open' && !first) refresh();
      first = false;
    });
    return () => {
      offMessage();
      offState();
    };
  }, [socket, refresh, patchSession]);

  const upsert = useCallback((workspace: WorkspaceRecord) => dispatch({ type: 'upsert', workspace }), []);

  return { workspaces, loading: state.loading, error: state.error, refresh, upsert };
}
