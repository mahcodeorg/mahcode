// Navigation and mutation actions behind the workspace shell: open a workspace
// or session, create a workspace, move a session, mark read, send to the agent.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import { ApiError } from '../api/errors';
import type { SessionRecord } from '../api/types';
import type { CreateWorkspaceRequest, WorkspaceRecord } from '../api/workspaces';
import { workspaceRoutes } from '../api/workspaces';
import { createWorkspace, markSessionRead } from '../api/workspacesHttp';
import type { MahcodeSocket } from '../api/ws';
import { toast } from '../components/ui/Toast';
import { newId } from '../lib/id';
import { NO_SESSION, trackRead } from './readState';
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
  /** Open an unsent new-session draft in a workspace (nothing is created until the first message). */
  openDraftInWorkspace: (workspaceId: string) => void;
  /** Whether the user is actively viewing the active session (tab visible and mobile drawer closed). */
  viewing?: boolean;
  /** Whether the currently active session belongs to a bot with an unseen compaction checkpoint. */
  activeBotCompacted?: boolean;
  /** Optimistically clears the active bot's compacted-since-read hint. */
  onClearBotCompacted?: (sessionId: string) => void;
}

const CLOSED: NewWorkspaceDialogState = { open: false, pending: false, error: null };

function describe(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.code === 'git_not_installed') {
      return 'Git is not installed on this machine. Install Git to create isolated worktrees.';
    }
    if (error.code === 'not_git' || error.code === 'not_a_git_repo') {
      return 'This folder is not a Git repository.';
    }
    return error.detail ?? error.code ?? error.message;
  }
  return (error as Error).message;
}

export function useShellActions(deps: Deps) {
  const {
    api,
    socket,
    sessions,
    active,
    upsertSession,
    patchSession,
    upsertWorkspace,
    select,
    setActiveWorkspace,
    openDraftInWorkspace,
    viewing = true,
    activeBotCompacted = false,
    onClearBotCompacted,
  } = deps;
  const [dialog, setDialog] = useState<NewWorkspaceDialogState>(CLOSED);

  const openSession = useCallback(
    (sessionId: string, workspaceId: string | null) => {
      if (workspaceId) setActiveWorkspace(workspaceId);
      select(sessionId);
    },
    [select, setActiveWorkspace],
  );

  /** Open the workspace's most recent session, or a new-session draft when it has none. */
  const openWorkspace = useCallback(
    (workspaceId: string) => {
      setActiveWorkspace(workspaceId);
      const recent = mostRecentSession(sessions, workspaceId);
      if (recent) select(recent.id);
      else openDraftInWorkspace(workspaceId);
    },
    [sessions, select, setActiveWorkspace, openDraftInWorkspace],
  );

  const submitNewWorkspace = useCallback(
    async (request: CreateWorkspaceRequest, projectId: string) => {
      setDialog((d) => ({ ...d, pending: true, error: null }));
      try {
        const created = await createWorkspace(api.workspaceClient(), projectId, request);
        upsertWorkspace(created.workspace);
        setActiveWorkspace(created.workspace.id);
        setDialog(CLOSED);
        if (created.session_id) {
          upsertSession(await api.getSession(created.session_id));
          select(created.session_id);
        } else {
          openDraftInWorkspace(created.workspace.id);
        }
      } catch (error) {
        setDialog((d) => ({ ...d, pending: false, error: describe(error) }));
      }
    },
    [api, upsertWorkspace, upsertSession, select, setActiveWorkspace, openDraftInWorkspace],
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

  // Opening (or finishing a turn in) an unread session marks it read. The patch
  // is applied before the request: patching on the response could hide a reply
  // that finished in the meantime. If the request fails, revert the optimistic
  // clear and retry once when the socket next opens (avoiding a retry loop).
  const activeId = active?.id ?? null;
  const unread = active?.unread === true;
  const markedUnread = active?.marked_unread;
  const readTracker = useRef(NO_SESSION);
  const pendingReadRef = useRef<string | null>(null);
  const activeIdRef = useRef(activeId);
  const viewingRef = useRef(viewing);
  activeIdRef.current = activeId;
  viewingRef.current = viewing;

  const onClearBotCompactedRef = useRef(onClearBotCompacted);
  const pendingReadHadUnreadRef = useRef(false);
  onClearBotCompactedRef.current = onClearBotCompacted;

  useEffect(() => {
    if (pendingReadRef.current && pendingReadRef.current !== activeId) {
      pendingReadRef.current = null;
      pendingReadHadUnreadRef.current = false;
    }
    if (!viewing) {
      readTracker.current = NO_SESSION;
      return;
    }
    const { tracker, markRead } = trackRead(
      readTracker.current,
      activeId ? { id: activeId, unread, marked_unread: markedUnread } : null,
    );
    readTracker.current = tracker;
    const clearCompacted = activeBotCompacted && markedUnread !== true;
    if (!activeId || (!markRead && !clearCompacted)) return;
    if (pendingReadRef.current === activeId) return;
    if (markRead) patchSession(activeId, { unread: false, marked_unread: false });
    if (clearCompacted) onClearBotCompactedRef.current?.(activeId);
    markSessionRead(api.workspaceClient(), activeId).catch(() => {
      if (activeIdRef.current === activeId) {
        pendingReadRef.current = activeId;
        pendingReadHadUnreadRef.current = markRead;
        if (markRead) patchSession(activeId, { unread: true });
      }
    });
  }, [api, activeId, unread, markedUnread, viewing, activeBotCompacted, patchSession]);

  useEffect(() => {
    return socket.onState((state) => {
      if (state !== 'open') return;
      const pendingId = pendingReadRef.current;
      if (!pendingId || pendingId !== activeIdRef.current || !viewingRef.current) return;
      const hadUnread = pendingReadHadUnreadRef.current;
      pendingReadRef.current = null;
      pendingReadHadUnreadRef.current = false;
      if (hadUnread) patchSession(pendingId, { unread: false, marked_unread: false });
      onClearBotCompactedRef.current?.(pendingId);
      markSessionRead(api.workspaceClient(), pendingId).catch(() => {
        if (activeIdRef.current === pendingId) {
          pendingReadRef.current = pendingId;
          pendingReadHadUnreadRef.current = hadUnread;
          if (hadUnread) patchSession(pendingId, { unread: true });
        }
      });
    });
  }, [api, socket, patchSession]);

  // A question or permission request shown in the open session: tell the daemon
  // it was read, once. A "mark as unread" by hand stays.
  const seenPrompts = useRef(new Set<string>());
  const markedUnreadRef = useRef(markedUnread);
  markedUnreadRef.current = markedUnread;
  const seePrompt = useCallback(
    (sessionId: string, requestId: string) => {
      if (sessionId !== activeIdRef.current || !viewingRef.current || seenPrompts.current.has(requestId)) return;
      const tracker = readTracker.current;
      if (markedUnreadRef.current === true || (tracker.id === sessionId && tracker.held)) return;
      seenPrompts.current.add(requestId);
      markSessionRead(api.workspaceClient(), sessionId).catch(() => seenPrompts.current.delete(requestId));
    },
    [api],
  );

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
    openWorkspace,
    newSessionIn: openDraftInWorkspace,
    moveSession,
    sendToAgent,
    seePrompt,
  };
}
