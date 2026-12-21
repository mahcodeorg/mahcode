import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { PaletteItem } from './CommandPalette';

/** A configured host other than the active one, with whatever data it has loaded. */
export interface PaletteHostData {
  id: string;
  label: string;
  projects: readonly ProjectRecord[];
  workspaces: readonly WorkspaceRecord[];
  sessions: readonly SessionRecord[];
}

export interface BuildPaletteItemsInput {
  /** Active host label; with `otherHosts` it labels the active host's items too. */
  activeHostLabel?: string;
  /** Other configured hosts: their items are listed and "Switch to <host>" actions added. */
  otherHosts?: readonly PaletteHostData[];
  onSelectHostWorkspace?: (hostId: string, workspaceId: string) => void;
  onSelectHostSession?: (hostId: string, workspaceId: string, sessionId: string) => void;
  onSwitchHost?: (hostId: string) => void;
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
  const otherHosts = input.otherHosts ?? [];
  const multiHost = otherHosts.length > 0;
  /** Detail line, prefixed with the host name when several hosts exist. */
  const withHost = (host: string | undefined, detail: string | undefined) =>
    multiHost && host ? (detail ? `${host} · ${detail}` : host) : detail;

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
    const keywords = joinKeywords([workspace.name, branch, projectName, multiHost ? input.activeHostLabel : undefined]);
    const shownDetail = withHost(input.activeHostLabel, detail);
    items.push({
      id: `workspace:${workspace.id}`,
      section: 'workspaces',
      label: workspaceLabel(workspace),
      ...(shownDetail ? { detail: shownDetail } : {}),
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
    const keywords = joinKeywords([session.agent, parentWorkspace, projectName, multiHost ? input.activeHostLabel : undefined]);
    const shownDetail = withHost(input.activeHostLabel, detail);
    items.push({
      id: `session:${session.id}`,
      section: 'sessions',
      label: title ? title : 'Untitled session',
      ...(shownDetail ? { detail: shownDetail } : {}),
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
        detail: withHost(input.activeHostLabel, project.path),
        onSelect: () => onSelectProject(project.id),
      });
    }
  }

  for (const host of otherHosts) pushHostItems(items, host, input);

  if (input.onSwitchHost) {
    const switchHost = input.onSwitchHost;
    for (const host of otherHosts) {
      items.push({
        id: `action:switch-host:${host.id}`,
        section: 'actions',
        label: `Switch to ${host.label}`,
        keywords: 'host server daemon machine',
        onSelect: () => switchHost(host.id),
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

/** Workspaces, sessions and projects of a non-active host; opening one switches host first. */
function pushHostItems(items: PaletteItem[], host: PaletteHostData, input: BuildPaletteItemsInput): void {
  const { onSelectHostWorkspace, onSelectHostSession } = input;
  const projectNames = new Map(host.projects.map((p) => [p.id, p.name]));
  const workspaceLabels = new Map(host.workspaces.map((w) => [w.id, workspaceLabel(w)]));
  const prefix = `host:${host.id}:`;
  if (onSelectHostWorkspace) {
    const sorted = [...host.workspaces].sort((a, b) => timestampMs(b.last_activity_at) - timestampMs(a.last_activity_at));
    for (const workspace of sorted) {
      if (workspace.archived_at) continue;
      const projectName = projectNames.get(workspace.project_id);
      const detail = workspace.git?.branch?.trim() || projectName;
      const keywords = joinKeywords([workspace.name, workspace.git?.branch, projectName, host.label]);
      items.push({
        id: `${prefix}workspace:${workspace.id}`,
        section: 'workspaces',
        label: workspaceLabel(workspace),
        detail: detail ? `${host.label} · ${detail}` : host.label,
        ...(keywords ? { keywords } : {}),
        onSelect: () => onSelectHostWorkspace(host.id, workspace.id),
      });
    }
  }
  if (onSelectHostSession) {
    const sorted = host.sessions
      .filter((s) => !s.parent_session_id && s.workspace_id)
      .sort((a, b) => timestampMs(b.updated_at) - timestampMs(a.updated_at));
    for (const session of sorted) {
      const workspaceId = session.workspace_id as string;
      const parent = workspaceLabels.get(workspaceId);
      const detail = parent ?? projectNames.get(session.project_id);
      const title = session.title?.trim();
      const keywords = joinKeywords([session.agent, parent, projectNames.get(session.project_id), host.label]);
      items.push({
        id: `${prefix}session:${session.id}`,
        section: 'sessions',
        label: title ? title : 'Untitled session',
        detail: detail ? `${host.label} · ${detail}` : host.label,
        ...(keywords ? { keywords } : {}),
        onSelect: () => onSelectHostSession(host.id, workspaceId, session.id),
      });
    }
  }
  if (onSelectHostWorkspace) {
    for (const project of host.projects) {
      if (project.hidden_at != null) continue;
      const own = host.workspaces.filter((w) => w.project_id === project.id && !w.archived_at);
      const target = own.find((w) => w.kind === 'primary') ?? own[0];
      items.push({
        id: `${prefix}project:${project.id}`,
        section: 'projects',
        label: project.name,
        detail: `${host.label} · ${project.path}`,
        keywords: host.label,
        onSelect: () =>
          target ? onSelectHostWorkspace(host.id, target.id) : input.onSwitchHost?.(host.id),
      });
    }
  }
}
