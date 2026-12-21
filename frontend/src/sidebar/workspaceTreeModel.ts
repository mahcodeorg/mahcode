// Pure sidebar tree builder: filters, groups, and sorts workspaces and their
// sessions according to `SidebarPrefs` (§5.2).

import type { ProjectRecord, SessionRecord } from '../api/types';
import type { SidebarPrefs } from '../api/uiState';
import type { SessionUiState, WorkspaceRecord } from '../api/workspaces';
import { SESSION_UI_STATE_PRIORITY } from '../api/workspaces';
import { rollupSessionsState } from '../workspace/status';

export interface WorkspaceNode {
  workspace: WorkspaceRecord;
  project: ProjectRecord | null;
  sessions: SessionRecord[];
  state: SessionUiState;
  label: string;
  children: WorkspaceNode[];
}

export interface SidebarGroup {
  key: string;
  label: string;
  project?: ProjectRecord;
  status?: SessionUiState;
  workspaces: WorkspaceNode[];
  /** Nested sub-project groups (project grouping only, one level). */
  children?: SidebarGroup[];
}

const SMART_STATE_ORDER: Record<SessionUiState, number> = {
  'needs-you': 0,
  working: 1,
  failed: 2,
  'done-unread': 3,
  done: 4,
  idle: 5,
};

function matchesSessionFilter(
  node: WorkspaceNode,
  filter: SidebarPrefs['filter'],
): boolean {
  if (filter === 'active') {
    return (
      node.state === 'needs-you' ||
      node.state === 'working' ||
      node.state === 'failed'
    );
  }
  if (filter === 'unread') {
    return (
      node.state === 'done-unread' ||
      node.sessions.some((s) => Boolean(s.unread)) ||
      node.children.some((c) => c.state === 'done-unread' || c.sessions.some((s) => Boolean(s.unread)))
    );
  }
  return true;
}

function findTopLevelParent(
  node: WorkspaceNode,
  nodeById: ReadonlyMap<string, WorkspaceNode>,
): WorkspaceNode | null {
  const visited = new Set<string>([node.workspace.id]);
  let current: WorkspaceNode = node;
  let topParent: WorkspaceNode | null = null;
  while (current.workspace.parent_workspace_id) {
    const parentId = current.workspace.parent_workspace_id;
    if (visited.has(parentId)) return null;
    const parent = nodeById.get(parentId);
    if (
      !parent ||
      parent.workspace.archived_at != null ||
      parent.workspace.project_id !== current.workspace.project_id
    ) {
      break;
    }
    visited.add(parentId);
    topParent = parent;
    current = parent;
  }
  return topParent;
}

function compareNodes(a: WorkspaceNode, b: WorkspaceNode, sort: SidebarPrefs['sort']): number {
  const aPinned = a.workspace.pinned_at != null ? 0 : 1;
  const bPinned = b.workspace.pinned_at != null ? 0 : 1;
  if (aPinned !== bPinned) return aPinned - bPinned;

  if (sort === 'smart') {
    const diff = SMART_STATE_ORDER[a.state] - SMART_STATE_ORDER[b.state];
    if (diff !== 0) return diff;
    return b.workspace.last_activity_at.localeCompare(a.workspace.last_activity_at);
  }
  if (sort === 'recent') {
    return b.workspace.last_activity_at.localeCompare(a.workspace.last_activity_at);
  }
  if (sort === 'name') {
    return a.label.localeCompare(b.label);
  }
  // manual
  const ao = a.workspace.sort_order ?? Number.MAX_SAFE_INTEGER;
  const bo = b.workspace.sort_order ?? Number.MAX_SAFE_INTEGER;
  if (ao !== bo) return ao - bo;
  return a.label.localeCompare(b.label);
}

/**
 * Build ordered sidebar groups from projects, workspaces, sessions, and prefs.
 */
export function buildSidebarTree(
  projects: readonly ProjectRecord[],
  workspaces: readonly WorkspaceRecord[],
  sessions: readonly SessionRecord[],
  prefs: SidebarPrefs,
): SidebarGroup[] {
  const projectById = new Map<string, ProjectRecord>();
  for (const project of projects) {
    if (!project.hidden_at) {
      projectById.set(project.id, project);
    }
  }

  const sessionsByWorkspace = new Map<string, SessionRecord[]>();
  for (const session of sessions) {
    if (!session.workspace_id) continue;
    const list = sessionsByWorkspace.get(session.workspace_id);
    if (list) {
      list.push(session);
    } else {
      sessionsByWorkspace.set(session.workspace_id, [session]);
    }
  }

  const visibleNodes: WorkspaceNode[] = [];
  const nodeById = new Map<string, WorkspaceNode>();
  for (const workspace of workspaces) {
    const project = projectById.get(workspace.project_id) ?? null;
    if (!project) continue;
    if (!prefs.show_archived && workspace.archived_at != null) continue;
    if (!prefs.show_external_worktrees && workspace.kind === 'external') continue;

    const wsSessions = (sessionsByWorkspace.get(workspace.id) ?? []).slice().sort((a, b) =>
      b.updated_at.localeCompare(a.updated_at),
    );
    if (!prefs.show_empty_primary && workspace.kind === 'primary' && wsSessions.length === 0) {
      continue;
    }

    const node: WorkspaceNode = {
      workspace,
      project,
      sessions: wsSessions,
      state: rollupSessionsState(wsSessions),
      label: workspace.display_name || workspace.name,
      children: [],
    };
    visibleNodes.push(node);
    nodeById.set(workspace.id, node);
  }

  // Nest child workspaces one level under their top-level same-project ancestor (§4.8).
  const topLevelNodes: WorkspaceNode[] = [];
  for (const node of visibleNodes) {
    const parent = findTopLevelParent(node, nodeById);
    if (parent) {
      parent.children.push(node);
    } else {
      topLevelNodes.push(node);
    }
  }

  const nodes: WorkspaceNode[] = [];
  for (const node of topLevelNodes) {
    if (node.children.length > 0) {
      node.children.sort((a, b) => compareNodes(a, b, prefs.sort));
      node.state = rollupSessionsState([
        ...node.sessions,
        ...node.children.flatMap((c) => c.sessions),
      ]);
    }
    if (matchesSessionFilter(node, prefs.filter)) {
      nodes.push(node);
    }
  }

  if (prefs.group_by === 'none') {
    nodes.sort((a, b) => compareNodes(a, b, prefs.sort));
    return nodes.length > 0 ? [{ key: 'all', label: 'Workspaces', workspaces: nodes }] : [];
  }

  if (prefs.group_by === 'status') {
    const groups = new Map<SessionUiState, WorkspaceNode[]>();
    for (const node of nodes) {
      const list = groups.get(node.state);
      if (list) list.push(node);
      else groups.set(node.state, [node]);
    }
    const labels: Record<SessionUiState, string> = {
      'needs-you': 'Needs you',
      failed: 'Failed',
      working: 'Working',
      'done-unread': 'Unread',
      done: 'Done',
      idle: 'Idle',
    };
    return SESSION_UI_STATE_PRIORITY.filter((s) => groups.has(s)).map((status) => ({
      key: `status:${status}`,
      label: labels[status],
      status,
      workspaces: (groups.get(status) ?? []).sort((a, b) => compareNodes(a, b, prefs.sort)),
    }));
  }

  // Default: group by project.
  const byProject = new Map<string, WorkspaceNode[]>();
  for (const node of nodes) {
    const list = byProject.get(node.workspace.project_id);
    if (list) list.push(node);
    else byProject.set(node.workspace.project_id, [node]);
  }
  const groupFor = (project: ProjectRecord): SidebarGroup => ({
    key: `project:${project.id}`,
    label: project.name,
    project,
    workspaces: (byProject.get(project.id) ?? []).sort((a, b) => compareNodes(a, b, prefs.sort)),
  });
  const compareProjects = (a: ProjectRecord, b: ProjectRecord) => {
    const ao = a.sort_order ?? Number.MAX_SAFE_INTEGER;
    const bo = b.sort_order ?? Number.MAX_SAFE_INTEGER;
    if (ao !== bo) return ao - bo;
    return a.name.localeCompare(b.name);
  };
  // A project nests only under an existing, visible, top-level project (one level).
  const parentOf = (project: ProjectRecord): ProjectRecord | null => {
    const parentId = project.parent_project_id;
    if (!parentId || parentId === project.id) return null;
    const parent = projectById.get(parentId);
    return parent && !parent.parent_project_id ? parent : null;
  };
  const childrenByParent = new Map<string, ProjectRecord[]>();
  const topLevel: ProjectRecord[] = [];
  for (const project of projectById.values()) {
    const parent = parentOf(project);
    if (!parent) {
      topLevel.push(project);
      continue;
    }
    const list = childrenByParent.get(parent.id);
    if (list) list.push(project);
    else childrenByParent.set(parent.id, [project]);
  }
  const groups: SidebarGroup[] = [];
  for (const project of topLevel.sort(compareProjects)) {
    const kids = (childrenByParent.get(project.id) ?? [])
      .filter((c) => byProject.has(c.id))
      .sort(compareProjects)
      .map(groupFor);
    if (!byProject.has(project.id) && kids.length === 0) continue;
    const group = groupFor(project);
    if (kids.length > 0) group.children = kids;
    groups.push(group);
  }
  return groups;
}
