// Navigation and mutation actions behind the workspace shell: open a workspace
// or session, create a workspace, move a session, mark read, send to the agent.

import { useCallback, useEffect, useState } from 'react';
import type { ApiClient } from '../api/http';
import { ApiError } from '../api/errors';
import type { SessionRecord } from '../api/types';
import type { CreateWorkspaceRequest, WorkspaceRecord } from '../api/workspaces';
import { workspaceRoutes } from '../api/workspaces';
import { createWorkspace, createWorkspaceSession, markSessionRead } from '../api/workspacesHttp';
import type { MahcodeSocket } from '../api/ws';
import { toast } from '../components/ui/Toast';
import { newId } from '../lib/id';
import { mostRecentSession } from './sessionPicking';

export interface NewWorkspaceDialogState {
  open: boolean;
  projectId?: string;
  pending: boolean;
  error: string | null;
}

interface Deps {
  api: ApiClient;
  socket: MahcodeSocket;
  sessions: readonly SessionRecord[];
  active: SessionRecord | null;
  upsertSession: (session: SessionRecord) => void;
  patchSession: (id: string, fields: Partial<SessionRecord>) => void;
  upsertWorkspace: (workspace: WorkspaceRecord) => void;
  select: (id: string | null) => void;
  setActiveWorkspace: (id: string | null) => void;
}

const CLOSED: NewWorkspaceDialogState = { open: false, pending: false, error: null };

function describe(error: unknown): string {
  if (error instanceof ApiError) return error.detail ?? error.code ?? error.message;
  return (error as Error).message;
}

export function useShellActions(deps: Deps) {
  const { api, socket, sessions, active, upsertSession, patchSession, upsertWorkspace, select, setActiveWorkspace } = deps;
  const [dialog, setDialog] = useState<NewWorkspaceDialogState>(CLOSED);

  const openSession = useCallback(
    (sessionId: string, workspaceId: string | null) => {
      if (workspaceId) setActiveWorkspace(workspaceId);
      select(sessionId);
    },
    [select, setActiveWorkspace],
  );

  /** Start a fresh session in a workspace and open it. */
  const newSessionIn = useCallback(
    async (workspaceId: string) => {
      try {
        const { session_id } = await createWorkspaceSession(api.workspaceClient(), workspaceId);
        upsertSession(await api.getSession(session_id));
        setActiveWorkspace(workspaceId);
        select(session_id);
      } catch (error) {
        toast(`Could not create session: ${describe(error)}`, 'error');
      }
    },
    [api, upsertSession, select, setActiveWorkspace],
  );

  /** Open the workspace's most recent session, or start one when it has none. */
  const openWorkspace = useCallback(
    async (workspaceId: string) => {
      setActiveWorkspace(workspaceId);
      const recent = mostRecentSession(sessions, workspaceId);
      if (recent) return select(recent.id);
      try {
        const { session_id } = await createWorkspaceSession(api.workspaceClient(), workspaceId);
        upsertSession(await api.getSession(session_id));
        select(session_id);
      } catch (error) {
        toast(`Could not open workspace: ${describe(error)}`, 'error');
      }
    },
    [api, sessions, select, setActiveWorkspace, upsertSession],
  );

  const submitNewWorkspace = useCallback(
    async (request: CreateWorkspaceRequest, projectId: string) => {
      setDialog((d) => ({ ...d, pending: true, error: null }));
      try {
        const created = await createWorkspace(api.workspaceClient(), projectId, { start_session: {}, ...request });
        upsertWorkspace(created.workspace);
        setActiveWorkspace(created.workspace.id);
        setDialog(CLOSED);
        if (created.session_id) {
          upsertSession(await api.getSession(created.session_id));
          select(created.session_id);
        }
      } catch (error) {
        setDialog((d) => ({ ...d, pending: false, error: describe(error) }));
      }
    },
    [api, upsertWorkspace, upsertSession, select, setActiveWorkspace],
  );

  const moveSession = useCallback(
    (sessionId: string, workspaceId: string) => {
      api
        .workspaceClient()
        .request('PATCH', workspaceRoutes.session(sessionId), { workspace_id: workspaceId })
        .then(() => patchSession(sessionId, { workspace_id: workspaceId }))
        .catch((error: unknown) => toast(`Could not move session: ${describe(error)}`, 'error'));
    },
    [api, patchSession],
  );

  // Opening (or finishing a turn in) an unread session marks it read.
  const activeId = active?.id ?? null;
  const unread = active?.unread === true;
  useEffect(() => {
    if (!activeId || !unread) return;
    markSessionRead(api.workspaceClient(), activeId)
      .then(() => patchSession(activeId, { unread: false }))
      .catch(() => undefined);
  }, [api, activeId, unread, patchSession]);

  /** Review-panel text goes to the focused session (steering it while a turn runs). */
  const sendToAgent = useCallback(
    (text: string) => {
      if (!active) return;
      const model = active.selected_model ?? null;
      const sent =
        active.status === 'running'
          ? socket.send({ command: 'steer', session_id: active.id, steer_id: newId(), content: text })
          : socket.send({ command: 'send_message', session_id: active.id, content: text, message_id: newId(), model });
      if (!sent) toast('Not connected: could not send to the session', 'error');
    },
    [active, socket],
  );

  return {
    dialog,
    openNewWorkspace: useCallback((projectId?: string) => setDialog({ ...CLOSED, open: true, projectId }), []),
    closeNewWorkspace: useCallback(() => setDialog(CLOSED), []),
    submitNewWorkspace,
    openSession,
    openWorkspace: useCallback((id: string) => void openWorkspace(id), [openWorkspace]),
    newSessionIn: useCallback((id: string) => void newSessionIn(id), [newSessionIn]),
    moveSession,
    sendToAgent,
  };
}
