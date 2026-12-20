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
  it('groups by project, hides archived/external by default, and sorts smart', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, DEFAULT_UI_PREFS.sidebar);
    expect(groups).toHaveLength(1);
    expect(groups[0]!.label).toBe('mahcode');
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w2', 'w1']);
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
    expect(groups[1]!.workspaces.map((w) => w.workspace.id)).toEqual(['w2', 'w3', 'w1']);
  });

  it('groups by status and filters active sessions', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, {
      ...DEFAULT_UI_PREFS.sidebar,
      group_by: 'status',
      filter: 'active',
    });
    expect(groups).toHaveLength(1);
    expect(groups[0]!.status).toBe('working');
    expect(groups[0]!.workspaces[0]!.workspace.id).toBe('w2');
  });

  it('hides empty primary workspace when show_empty_primary is false', () => {
    const groups = buildSidebarTree(projects, workspaces, sessions, {
      ...DEFAULT_UI_PREFS.sidebar,
      show_empty_primary: false,
    });
    expect(groups[0]!.workspaces.map((w) => w.workspace.id)).toEqual(['w2']);
  });
});
