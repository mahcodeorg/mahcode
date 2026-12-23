import { describe, expect, it } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../api/types';
import { DEFAULT_UI_PREFS } from '../api/uiState';
import type { WorkspaceRecord } from '../api/workspaces';
import { buildSidebarTree } from './workspaceTreeModel';

const projects: ProjectRecord[] = [
  { id: 'p1', name: 'mahcode', path: '/repo/mahcode', created_at: '2026-12-01T00:00:00Z' },
  { id: 'p2', name: 'docs', path: '/repo/docs', created_at: '2026-12-01T00:00:00Z' },
];

const workspaces: WorkspaceRecord[] = [
  {
    id: 'w1',
    project_id: 'p1',
    path: '/repo/mahcode',
    kind: 'primary',
    name: 'main',
    display_name: null,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'none',
    pinned_at: null,
    archived_at: null,
    sort_order: 0,
    last_activity_at: '2026-12-20T18:00:00Z',
    created_at: '2026-12-01T00:00:00Z',
    git: null,
  },
  {
    id: 'w2',
    project_id: 'p1',
    path: '/wt/feat',
    kind: 'managed',
    name: 'feat',
    display_name: 'Feature A',
    base_ref: 'origin/main',
    parent_workspace_id: 'w1',
    created_by_session_id: null,
    note: '',
    setup_state: 'ok',
    pinned_at: null,
    archived_at: null,
    sort_order: 1,
    last_activity_at: '2026-12-20T19:00:00Z',
    created_at: '2026-12-19T00:00:00Z',
    git: null,
  },
  {
    id: 'w3',
    project_id: 'p1',
    path: '/wt/ext',
    kind: 'external',
    name: 'ext',
    display_name: null,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'none',
    pinned_at: null,
    archived_at: null,
    sort_order: 2,
    last_activity_at: '2026-12-20T20:00:00Z',
    created_at: '2026-12-19T00:00:00Z',
    git: null,
  },
  {
    id: 'w4',
    project_id: 'p2',
    path: '/repo/docs',
    kind: 'primary',
    name: 'docs-main',
    display_name: null,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'none',
    pinned_at: null,
    archived_at: '2026-12-18T00:00:00Z',
    sort_order: 0,
    last_activity_at: '2026-12-18T00:00:00Z',
    created_at: '2026-12-01T00:00:00Z',
    git: null,
  },
];

const sessions: SessionRecord[] = [
  {
    id: 's1',
    project_id: 'p1',
    workspace_id: 'w2',
    parent_session_id: null,
    agent: 'coder',
    title: 'Running task',
    status: 'running',
    created_at: '2026-12-20T19:00:00Z',
    updated_at: '2026-12-20T19:05:00Z',
  },
];

describe('buildSidebarTree (§5.2)', () => {
  it('groups by project, hides archived/external by default, nests child under parent, and keeps the arranged order', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, DEFAULT_UI_PREFS.sidebar);
    expect(groups).toHaveLength(1);
    expect(groups[0]!.label).toBe('mahcode');
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w1']);
    expect(groups[0]!.workspaces[0]!.children.map((c) => c.workspace.id)).toEqual(['w2']);
  });

  it('includes external and archived workspaces when prefs enable them', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, {
      ...DEFAULT_UI_PREFS.sidebar,
      show_external_worktrees: true,
      show_archived: true,
    });
    expect(groups).toHaveLength(2);
    expect(groups[0]!.label).toBe('docs');
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w4']);
    expect(groups[1]!.label).toBe('mahcode');
    expect(groups[1]!.workspaces.map((w) => w.workspace.id)).toEqual(['w1', 'w3']);
    expect(groups[1]!.workspaces[0]!.children.map((c) => c.workspace.id)).toEqual(['w2']);
  });

  it('groups by status and filters active sessions (including child rollup)', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, {
      ...DEFAULT_UI_PREFS.sidebar,
      group_by: 'status',
      filter: 'active',
    });
    expect(groups).toHaveLength(1);
    expect(groups[0]!.status).toBe('working');
    expect(groups[0]!.workspaces[0]!.workspace.id).toBe('w1');
    expect(groups[0]!.workspaces[0]!.children.map((c) => c.workspace.id)).toEqual(['w2']);
  });

  it('hides empty primary workspace when show_empty_primary is false', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, {
      ...DEFAULT_UI_PREFS.sidebar,
      show_empty_primary: false,
    });
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w2']);
  });

  it('flattens grandchild workspaces to one level under the top-level ancestor', () => {
    const grandchild: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'w5',
      name: 'grandchild',
      display_name: 'Grandchild',
      parent_workspace_id: 'w2',
      last_activity_at: '2026-12-20T21:00:00Z',
    };
    const groups = buildSidebarTree(projects, [...workspaces, grandchild], sessions, DEFAULT_UI_PREFS.sidebar);
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w1']);
    const children = groups[0]!.workspaces[0]!.children;
    expect(children.map((c) => c.workspace.id)).toEqual(['w2', 'w5']);
    expect(children.every((c) => c.children.length === 0)).toBe(true);
  });

  it('keeps orphan workspaces top-level when parent is missing', () => {
    const orphan: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'w-orphan',
      name: 'orphan',
      display_name: 'Orphan',
      parent_workspace_id: 'missing-id',
    };
    const groups = buildSidebarTree(projects, [...workspaces, orphan], sessions, DEFAULT_UI_PREFS.sidebar);
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w1', 'w-orphan']);
  });

  it('keeps child top-level when parent is archived (even if show_archived is true)', () => {
    const archivedParent: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'w-arch',
      name: 'arch',
      display_name: 'Archived Parent',
      parent_workspace_id: null,
      archived_at: '2026-12-19T00:00:00Z',
    };
    const childOfArchived: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'w-child-arch',
      name: 'child-arch',
      display_name: 'Child of Archived',
      parent_workspace_id: 'w-arch',
    };
    const groups = buildSidebarTree(
      projects,
      [...workspaces, archivedParent, childOfArchived],
      sessions,
      { ...DEFAULT_UI_PREFS.sidebar, show_archived: true },
    );
    const mahcode = groups.find((g) => g.label === 'mahcode')!;
    expect(mahcode.workspaces.map((w) => w.workspace.id)).toContain('w-child-arch');
    const archNode = mahcode.workspaces.find((w) => w.workspace.id === 'w-arch')!;
    expect(archNode.children).toHaveLength(0);
  });

  it('ignores cross-project parent_workspace_id', () => {
    const crossProjectChild: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'w-cross',
      project_id: 'p2',
      name: 'cross',
      display_name: 'Cross Project',
      parent_workspace_id: 'w1',
    };
    const groups = buildSidebarTree(projects, [...workspaces, crossProjectChild], sessions, DEFAULT_UI_PREFS.sidebar);
    const docs = groups.find((g) => g.label === 'docs')!;
    expect(docs.workspaces.map((w) => w.workspace.id)).toEqual(['w-cross']);
    const mahcode = groups.find((g) => g.label === 'mahcode')!;
    expect(mahcode.workspaces[0]!.children.map((c) => c.workspace.id)).toEqual(['w2']);
  });

  it('rolls up child session statuses into parent using §3.5 priority without double counting', () => {
    const child2: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'w-child-needs',
      name: 'needs',
      display_name: 'Needs You Worker',
      parent_workspace_id: 'w1',
    };
    const extraSessions: SessionRecord[] = [
      ...sessions,
      {
        id: 's-needs',
        project_id: 'p1',
        workspace_id: 'w-child-needs',
        parent_session_id: null,
        agent: 'coder',
        title: 'Blocked task',
        status: 'idle',
        attention: 'question',
        created_at: '2026-12-20T19:10:00Z',
        updated_at: '2026-12-20T19:15:00Z',
      },
    ];
    const groups = buildSidebarTree(
      projects,
      [...workspaces, child2],
      extraSessions,
      DEFAULT_UI_PREFS.sidebar,
    );
    expect(groups[0]!.workspaces).toHaveLength(1);
    expect(groups[0]!.workspaces[0]!.state).toBe('needs-you');
    expect(groups[0]!.workspaces[0]!.children.map((c) => c.workspace.id)).toEqual([
      'w-child-needs',
      'w2',
    ]);
  });

  it('keeps 2-cycle members top-level without dropping any node', () => {
    const cycA: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'cyc-a',
      name: 'cyc-a',
      display_name: 'Cycle A',
      parent_workspace_id: 'cyc-b',
    };
    const cycB: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'cyc-b',
      name: 'cyc-b',
      display_name: 'Cycle B',
      parent_workspace_id: 'cyc-a',
    };
    const groups = buildSidebarTree(
      projects,
      [cycA, cycB],
      [],
      { ...DEFAULT_UI_PREFS.sidebar, sort: 'name' },
    );
    expect(groups).toHaveLength(1);
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['cyc-a', 'cyc-b']);
    expect(groups[0]!.workspaces.every((w) => w.children.length === 0)).toBe(true);
  });

  it('keeps 3-cycle members and a child hanging off the cycle top-level without dropping any node', () => {
    const c1: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'c1',
      name: 'c1',
      display_name: 'C1',
      parent_workspace_id: 'c3',
    };
    const c2: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'c2',
      name: 'c2',
      display_name: 'C2',
      parent_workspace_id: 'c1',
    };
    const c3: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'c3',
      name: 'c3',
      display_name: 'C3',
      parent_workspace_id: 'c2',
    };
    const hanging: WorkspaceRecord = {
      ...workspaces[1]!,
      id: 'c-child',
      name: 'c-child',
      display_name: 'C-Child',
      parent_workspace_id: 'c2',
    };
    const groups = buildSidebarTree(
      projects,
      [hanging, c1, c2, c3],
      [],
      { ...DEFAULT_UI_PREFS.sidebar, sort: 'name' },
    );
    expect(groups).toHaveLength(1);
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual([
      'c-child',
      'c1',
      'c2',
      'c3',
    ]);
    expect(groups[0]!.workspaces.every((w) => w.children.length === 0)).toBe(true);
  });
});
