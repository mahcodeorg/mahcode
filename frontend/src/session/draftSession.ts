// A new session is a client-side draft until the first message is sent; only
// then is it created on the daemon. Pure helpers for that flow.

import type { ModelInfo, ProjectRecord, SessionRecord } from '../api/types';
import type { WorkspaceRecord } from '../api/workspaces';
import { parseModelEffort } from '../lib/models';
import { browserStore, loadLastModel } from '../store/servers';

/** Where an unsent session will be created. `workspaceId` is null when the project has no workspace yet. */
export interface SessionDraft {
  workspaceId: string | null;
  projectId: string | null;
  /** Model picked from the tab strip's "+" menu (e.g. an engine); null/absent = the usual default. */
  model?: string | null;
}

/** Primary workspace of a project, else its first workspace. */
export function primaryWorkspace(workspaces: readonly WorkspaceRecord[], projectId: string): WorkspaceRecord | null {
  const own = workspaces.filter((w) => w.project_id === projectId);
  return own.find((w) => w.kind === 'primary') ?? own[0] ?? null;
}

export function draftInWorkspace(workspaces: readonly WorkspaceRecord[], workspaceId: string): SessionDraft {
  const ws = workspaces.find((w) => w.id === workspaceId);
  return { workspaceId, projectId: ws?.project_id ?? null };
}

export function draftInProject(workspaces: readonly WorkspaceRecord[], projectId: string): SessionDraft {
  return { workspaceId: primaryWorkspace(workspaces, projectId)?.id ?? null, projectId };
}

/** Draft for "new session next to this one" (slash `/new`). */
export function draftBesideSession(
  workspaces: readonly WorkspaceRecord[],
  session: Pick<SessionRecord, 'workspace_id' | 'project_id'>,
): SessionDraft | null {
  if (session.workspace_id) return draftInWorkspace(workspaces, session.workspace_id);
  return session.project_id ? draftInProject(workspaces, session.project_id) : null;
}

export function sameDraft(a: SessionDraft | null, b: SessionDraft | null): boolean {
  if (a === null || b === null) return a === b;
  return a.workspaceId === b.workspaceId && a.projectId === b.projectId;
}

/** Storage key of the unsent first-message text for a draft. */
export function draftComposerKey(serverId: string, draft: SessionDraft): string {
  return `mahcode.draft.${serverId}.new.${draft.workspaceId ?? draft.projectId ?? 'none'}`;
}

/** Display label for the draft header: workspace name, else project name. */
export function draftLabel(
  draft: SessionDraft,
  workspaces: readonly WorkspaceRecord[],
  projects: readonly ProjectRecord[],
): string | null {
  const ws = workspaces.find((w) => w.id === draft.workspaceId);
  if (ws) return ws.display_name || ws.name;
  return projects.find((p) => p.id === draft.projectId)?.name ?? null;
}

/** What the shell is showing, used to notice that the user navigated away from a draft. */
export interface NavSnapshot {
  activeId: string | null;
  focused: string | null;
  layoutWorkspaceId: string | null;
  autoRoute: boolean;
}

export type DraftNavAction = 'keep' | 'rebase' | 'discard';

/**
 * Compare the shell's navigation state with the one captured when the draft opened.
 * `rebase` covers the layout settling by itself (it loads after a workspace switch and
 * pulls the route to its focused tab); anything else that changed is the user leaving.
 */
export function draftNavigation(base: NavSnapshot, now: NavSnapshot): DraftNavAction {
  if (now.autoRoute !== base.autoRoute) return 'discard';
  if (now.activeId === base.activeId && now.focused === base.focused && now.layoutWorkspaceId === base.layoutWorkspaceId) {
    return 'keep';
  }
  if (now.layoutWorkspaceId !== base.layoutWorkspaceId) return 'rebase';
  if (now.activeId === base.activeId && (now.focused === null || base.focused === null)) return 'rebase';
  if (base.activeId === null && now.activeId !== null && now.activeId === now.focused) return 'rebase';
  return 'discard';
}

/** Starting model of a session: its own, else the last one picked on this server, else the active/first of the catalog. */
export function pickDefaultModel(record: SessionRecord | null, models: ModelInfo[], serverId: string): string | null {
  const isAvailable = (id: string | null | undefined): boolean => {
    if (!id) return false;
    if (models.length === 0) return true;
    if (models.some((m) => m.id === id)) return true;
    const { baseId } = parseModelEffort(id);
    return Boolean(baseId && models.some((m) => m.id === baseId || parseModelEffort(m.id).baseId === baseId));
  };
  const available = (id: string | null | undefined) => (isAvailable(id) ? id! : null);
  return (
    available(record?.selected_model) ??
    available(loadLastModel(browserStore(), serverId)) ??
    models.find((m) => m.isActive)?.id ??
    models[0]?.id ??
    null
  );
}
