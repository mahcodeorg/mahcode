import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { PaletteItem } from './CommandPalette';

export interface BuildPaletteItemsInput {
  projects: readonly ProjectRecord[];
  workspaces: readonly WorkspaceRecord[];
  sessions: readonly SessionRecord[];
  onSelectWorkspace: (workspaceId: string, openInSplit: boolean) => void;
  onSelectSession: (sessionId: string, workspaceId: string | null, openInSplit: boolean) => void;
  onSelectProject?: (projectId: string) => void;
  onNewWorkspace?: () => void;
  onToggleSidebar?: () => void;
  onToggleRightPanel?: () => void;
  onOpenSettings?: () => void;
}

function timestampMs(value: string): number {
  const parsed = Date.parse(value);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function workspaceLabel(workspace: WorkspaceRecord): string {
  const title = workspace.display_name?.trim();
  return title ? title : workspace.name;
}

function joinKeywords(parts: readonly (string | null | undefined)[]): string | undefined {
  const text = parts
    .map((part) => part?.trim())
    .filter((part): part is string => Boolean(part))
    .join(' ');
  return text || undefined;
}

/** Build command-palette items ordered recent-first for workspaces and sessions (§5.4). */
export function buildPaletteItems(input: BuildPaletteItemsInput): PaletteItem[] {
  const {
    projects,
    workspaces,
    sessions,
    onSelectWorkspace,
    onSelectSession,
    onSelectProject,
    onNewWorkspace,
    onToggleSidebar,
    onToggleRightPanel,
    onOpenSettings,
  } = input;

  const projectNames = new Map<string, string>();
  for (const project of projects) {
    projectNames.set(project.id, project.name);
  }

  const workspaceLabels = new Map<string, string>();
  for (const workspace of workspaces) {
    workspaceLabels.set(workspace.id, workspaceLabel(workspace));
  }

  const items: PaletteItem[] = [];

  const sortedWorkspaces = [...workspaces].sort(
    (a, b) => timestampMs(b.last_activity_at) - timestampMs(a.last_activity_at),
  );
  for (const workspace of sortedWorkspaces) {
    const projectName = projectNames.get(workspace.project_id);
    const branch = workspace.git?.branch?.trim() || undefined;
    const detail = branch ?? projectName;
    const keywords = joinKeywords([workspace.name, branch, projectName]);
    items.push({
      id: `workspace:${workspace.id}`,
      section: 'workspaces',
      label: workspaceLabel(workspace),
      ...(detail ? { detail } : {}),
      ...(keywords ? { keywords } : {}),
      onSelect: (openInSplit) => onSelectWorkspace(workspace.id, openInSplit),
    });
  }

  const sortedSessions = [...sessions].sort(
    (a, b) => timestampMs(b.updated_at) - timestampMs(a.updated_at),
  );
  for (const session of sortedSessions) {
    const parentWorkspace = session.workspace_id
      ? workspaceLabels.get(session.workspace_id)
      : undefined;
    const projectName = projectNames.get(session.project_id);
    const detail = parentWorkspace ?? projectName;
    const title = session.title?.trim();
    const keywords = joinKeywords([session.agent, parentWorkspace, projectName]);
    items.push({
      id: `session:${session.id}`,
      section: 'sessions',
      label: title ? title : 'Untitled session',
      ...(detail ? { detail } : {}),
      ...(keywords ? { keywords } : {}),
      onSelect: (openInSplit) =>
        onSelectSession(session.id, session.workspace_id ?? null, openInSplit),
    });
  }

  if (onSelectProject) {
    for (const project of projects) {
      if (project.hidden_at != null) continue;
      items.push({
        id: `project:${project.id}`,
        section: 'projects',
        label: project.name,
        detail: project.path,
        onSelect: () => onSelectProject(project.id),
      });
    }
  }

  if (onNewWorkspace) {
    items.push({
      id: 'action:new-workspace',
      section: 'actions',
      label: 'New workspace',
      keywords: 'create worktree branch',
      onSelect: () => onNewWorkspace(),
    });
  }

  if (onToggleSidebar) {
    items.push({
      id: 'action:toggle-sidebar',
      section: 'actions',
      label: 'Toggle sidebar',
      keywords: 'panel left collapse expand',
      onSelect: () => onToggleSidebar(),
    });
  }

  if (onToggleRightPanel) {
    items.push({
      id: 'action:toggle-right-panel',
      section: 'actions',
      label: 'Toggle review panel',
      keywords: 'panel right diff changes',
      onSelect: () => onToggleRightPanel(),
    });
  }

  if (onOpenSettings) {
    items.push({
      id: 'action:settings',
      section: 'actions',
      label: 'Settings',
      keywords: 'preferences config',
      onSelect: () => onOpenSettings(),
    });
  }

  return items;
}
