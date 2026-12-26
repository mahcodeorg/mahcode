// Wires the sidebar's context-menu actions (sessions, workspaces, projects) to
// the daemon: optimistic session edits, workspace PATCH/DELETE, project removal.

import { useMemo } from 'react';
import type { ApiClient } from '../api/http';
import { ApiError } from '../api/errors';
import type { ProjectRecord, SessionRecord } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import { deleteWorkspace, markSessionRead, markSessionUnread, updateWorkspace } from '../api/workspacesHttp';
import { toast } from '../components/ui/Toast';
import { isDirtyWorkspaceError, type SidebarActions } from '../components/sidebar/sidebarActions';
import { copyText } from '../lib/clipboard';
import { resumeCommand, sessionTitle } from '../lib/sessionLabels';
import { projectSessionStats, removeProject } from '../session/projectActions';
import { useSessionActions } from '../session/useSessionActions';
import type { WorkspaceData } from '../session/useWorkspaceData';
import type { WorkspaceTree } from './useWorkspaceTree';

interface Deps {
  api: ApiClient;
  baseUrl: string;
  data: Pick<WorkspaceData, 'projects' | 'sessions' | 'patchSession' | 'patchProjects' | 'removeSession' | 'upsertSession' | 'refresh'>;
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
  const { patchSession, patchProjects, removeSession, upsertSession, refresh: refreshData, sessions } = data;
  const { workspaces, upsert, refresh: refreshTree } = tree;
  const { projects } = data;
  const projectsById = useMemo(() => new Map(projects.map((p) => [p.id, p])), [projects]);

  return useMemo<SidebarActions>(() => {
    const client = api.workspaceClient();
    return {
      session: {
        ...sessionActions,
        fork: (s: SessionRecord) => {
          void api
            .forkSession(s.id)
            .then((forked) => {
              upsertSession(forked);
              select(forked.id);
              refreshData();
              toast('Session forked', 'info');
            })
            .catch((error: unknown) => toast(`Could not fork session: ${describe(error)}`, 'error'));
        },
        toggleRead: (s: SessionRecord) => {
          const makeUnread = !s.unread;
          patchSession(s.id, { unread: makeUnread, marked_unread: makeUnread });
          (makeUnread ? markSessionUnread(client, s.id) : markSessionRead(client, s.id)).catch((error: unknown) => {
            patchSession(s.id, { unread: !makeUnread, marked_unread: !makeUnread });
            toast(`Could not update read state: ${describe(error)}`, 'error');
          });
        },
        copyName: (s) => void copyText(sessionTitle(s.title)).then(copied('Session name')),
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
        reorder: (changes) => {
          const byId = new Map(workspaces.map((w) => [w.id, w]));
          const known = changes.flatMap((c) => {
            const before = byId.get(c.id);
            return before ? [{ before, sort_order: c.sort_order }] : [];
          });
          for (const { before, sort_order } of known) upsert({ ...before, sort_order });
          void Promise.allSettled(
            known.map(({ before, sort_order }) => updateWorkspace(client, before.id, { sort_order })),
          ).then((results) => {
            const failed = results.find((r) => r.status === 'rejected');
            if (!failed) return;
            // Put back the whole move, including the writes that did land.
            for (const { before } of known) {
              upsert(before);
              updateWorkspace(client, before.id, { sort_order: before.sort_order })
                .catch(() => undefined)
                .finally(refreshTree);
            }
            toast(`Could not reorder workspaces: ${describe(failed.reason)}`, 'error');
          });
        },
        copyPath: (w) => void copyText(w.path).then(copied('Path')),
        copyBranch: (w) => {
          const branch = w.git?.branch;
          if (branch) void copyText(branch).then(copied('Branch'));
          else toast('This workspace has no branch', 'error');
        },
        remove: async (w, options) => {
          try {
            await deleteWorkspace(client, w.id, options?.force ? { force: true } : undefined);
            refreshTree();
            refreshData();
            return null;
          } catch (error) {
            const message = describe(error);
            const dirty = isDirtyWorkspaceError(error);
            if (error instanceof ApiError) {
              return { message, code: error.code, status: error.status, dirty };
            }
            return { message, dirty };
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
        reorder: (changes) => {
          const previous = changes.map((c) => ({
            id: c.id,
            fields: {
              sort_order: projectsById.get(c.id)?.sort_order ?? null,
              parent_project_id: projectsById.get(c.id)?.parent_project_id ?? null,
            },
          }));
          patchProjects(changes);
          Promise.all(changes.map((c) => api.patchProject(c.id, c.fields)))
            .then(refreshData)
            .catch((error: unknown) => {
              patchProjects(previous);
              refreshData();
              toast(`Could not reorder projects: ${describe(error)}`, 'error');
            });
        },
      },
    };
  }, [api, baseUrl, sessionActions, patchSession, removeSession, upsertSession, patchProjects, projectsById, refreshData, refreshTree, upsert, workspaces, sessions, activeId, select, openWorkspace, newSessionIn, moveSession]);
}
