// Wires the sidebar's context-menu actions (sessions, workspaces, projects) to
// the daemon: optimistic session edits, workspace PATCH/DELETE, project removal.

import { useMemo } from 'react';
import type { ApiClient } from '../api/http';
import { ApiError } from '../api/errors';
import type { ProjectRecord, SessionRecord } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import { deleteWorkspace, markSessionRead, markSessionUnread, updateWorkspace } from '../api/workspacesHttp';
import { toast } from '../components/ui/Toast';
import type { SidebarActions } from '../components/sidebar/sidebarActions';
import { copyText } from '../lib/clipboard';
import { resumeCommand } from '../lib/sessionLabels';
import { projectSessionStats, removeProject } from '../session/projectActions';
import { useSessionActions } from '../session/useSessionActions';
import type { WorkspaceData } from '../session/useWorkspaceData';
import type { WorkspaceTree } from './useWorkspaceTree';

interface Deps {
  api: ApiClient;
  baseUrl: string;
  data: Pick<WorkspaceData, 'sessions' | 'patchSession' | 'removeSession' | 'upsertSession' | 'refresh'>;
  tree: Pick<WorkspaceTree, 'workspaces' | 'upsert' | 'refresh'>;
  activeId: string | null;
  select: (id: string | null) => void;
  openWorkspace: (id: string) => void;
  newSessionIn: (workspaceId: string) => void;
  moveSession: (sessionId: string, workspaceId: string) => void;
}

function describe(error: unknown): string {
  if (error instanceof ApiError) return error.detail ?? error.code ?? error.message;
  return (error as Error).message;
}

const copied = (what: string) => (ok: boolean) => toast(ok ? `${what} copied` : 'Could not copy', ok ? 'info' : 'error');

export function useSidebarActions(deps: Deps): SidebarActions {
  const { api, baseUrl, data, tree, activeId, select, openWorkspace, newSessionIn, moveSession } = deps;
  const sessionActions = useSessionActions({
    api,
    data,
    onDeleted: (id) => {
      if (id === activeId) select(null);
    },
  });
  const { patchSession, removeSession, refresh: refreshData, sessions } = data;
  const { workspaces, upsert, refresh: refreshTree } = tree;

  return useMemo<SidebarActions>(() => {
    const client = api.workspaceClient();
    return {
      session: {
        ...sessionActions,
        toggleRead: (s: SessionRecord) => {
          const makeUnread = !s.unread;
          patchSession(s.id, { unread: makeUnread });
          (makeUnread ? markSessionUnread(client, s.id) : markSessionRead(client, s.id)).catch((error: unknown) => {
            patchSession(s.id, { unread: !makeUnread });
            toast(`Could not update read state: ${describe(error)}`, 'error');
          });
        },
        copyId: (s) => void copyText(s.id).then(copied('Session ID')),
        copyResume: (s) => {
          const origin = typeof window === 'undefined' ? null : window.location.origin;
          void copyText(resumeCommand(s.id, baseUrl, origin)).then(copied('Resume command'));
        },
        move: moveSession,
      },
      workspace: {
        open: openWorkspace,
        newSession: newSessionIn,
        update: (w: WorkspaceRecord, patch) => {
          updateWorkspace(client, w.id, patch)
            .then(upsert)
            .catch((error: unknown) => toast(`Could not update workspace: ${describe(error)}`, 'error'));
        },
        copyPath: (w) => void copyText(w.path).then(copied('Path')),
        copyBranch: (w) => {
          const branch = w.git?.branch;
          if (branch) void copyText(branch).then(copied('Branch'));
          else toast('This workspace has no branch', 'error');
        },
        remove: async (w) => {
          try {
            await deleteWorkspace(client, w.id);
            refreshTree();
            refreshData();
            return null;
          } catch (error) {
            return describe(error);
          }
        },
      },
      project: {
        newSessionInPrimary: (projectId) => {
          const own = workspaces.filter((w) => w.project_id === projectId);
          const target = own.find((w) => w.kind === 'primary') ?? own[0];
          if (target) newSessionIn(target.id);
          else toast('This project has no workspace yet', 'error');
        },
        remove: async (project: ProjectRecord) => {
          const ok = await removeProject(project, {
            deleteProject: (id) => api.deleteProject(id),
            removeSession,
            refresh: refreshData,
            onActiveDeleted: () => select(null),
            activeId,
            notify: toast,
          });
          if (ok) refreshTree();
          return ok;
        },
        stats: (projectId) => projectSessionStats(sessions, projectId),
      },
    };
  }, [api, baseUrl, sessionActions, patchSession, removeSession, refreshData, refreshTree, upsert, workspaces, sessions, activeId, select, openWorkspace, newSessionIn, moveSession]);
}
