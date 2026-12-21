import { describe, expect, it } from 'vitest';
import type { ProjectRecord } from '../api/types';
import { DEFAULT_UI_PREFS } from '../api/uiState';
import type { WorkspaceRecord } from '../api/workspaces';
import { canNestInto, dropModeFromOffset, planProjectDrop } from './projectReorder';
import { buildSidebarTree } from './workspaceTreeModel';

const prefs = { ...DEFAULT_UI_PREFS.sidebar, group_by: 'project' as const, sort: 'manual' as const, show_empty_primary: true };

function project(id: string, extra: Partial<ProjectRecord> = {}): ProjectRecord {
  return { id, name: id, path: `/r/${id}`, created_at: '2026-12-01T00:00:00Z', ...extra };
}

function workspace(projectId: string): WorkspaceRecord {
  return {
    id: `w-${projectId}`,
    project_id: projectId,
    path: `/r/${projectId}`,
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
    sort_order: null,
    last_activity_at: '2026-12-20T18:00:00Z',
    created_at: '2026-12-01T00:00:00Z',
    git: null,
  };
}

function tree(projects: ProjectRecord[]) {
  return buildSidebarTree(projects, projects.map((p) => workspace(p.id)), [], prefs);
}

describe('buildSidebarTree project order and nesting', () => {
  it('orders projects by sort_order, unset last', () => {
    const groups = tree([project('a'), project('b', { sort_order: 1 }), project('c', { sort_order: 0 })]);
    expect(groups.map((g) => g.project?.id)).toEqual(['c', 'b', 'a']);
  });

  it('renders nested projects inside their parent, one level', () => {
    const groups = tree([
      project('a', { sort_order: 0 }),
      project('b', { parent_project_id: 'a' }),
      project('c', { parent_project_id: 'b' }), // grandchild falls back to top level
    ]);
    expect(groups.map((g) => g.project?.id)).toEqual(['a', 'c']);
    expect(groups[0]?.children?.map((g) => g.project?.id)).toEqual(['b']);
  });

  it('keeps a parent without workspaces when a child has some, and ignores unknown/self parents', () => {
    const projects = [project('a'), project('b', { parent_project_id: 'a' }), project('s', { parent_project_id: 's' }), project('x', { parent_project_id: 'gone' })];
    const workspaces = [workspace('b'), workspace('s'), workspace('x')];
    const groups = buildSidebarTree(projects, workspaces, [], prefs);
    expect(groups.map((g) => g.project?.id)).toEqual(['a', 's', 'x']);
    expect(groups[0]?.workspaces).toHaveLength(0);
    expect(groups[0]?.children).toHaveLength(1);
  });
});

describe('planProjectDrop', () => {
  const groups = () => tree([project('a', { sort_order: 0 }), project('b', { sort_order: 1 }), project('c', { sort_order: 2 })]);

  it('reorders before/after and renumbers changed rows', () => {
    expect(planProjectDrop(groups(), 'c', 'a', 'before')).toEqual([
      { id: 'c', fields: { sort_order: 0 } },
      { id: 'a', fields: { sort_order: 1 } },
      { id: 'b', fields: { sort_order: 2 } },
    ]);
    expect(planProjectDrop(groups(), 'a', 'c', 'after').map((c) => c.id)).toEqual(['b', 'c', 'a']);
  });

  it('is a no-op when the order would not change or target is self', () => {
    expect(planProjectDrop(groups(), 'a', 'b', 'before')).toEqual([]);
    expect(planProjectDrop(groups(), 'a', 'a', 'nest')).toEqual([]);
  });

  it('nests onto another header', () => {
    expect(planProjectDrop(groups(), 'c', 'a', 'nest')).toEqual([{ id: 'c', fields: { parent_project_id: 'a' } }]);
  });

  it('refuses to nest a project that has children, or into a nested project', () => {
    const g = tree([project('a', { sort_order: 0 }), project('b', { parent_project_id: 'a' }), project('c', { sort_order: 2 })]);
    expect(canNestInto(g, 'a', 'c')).toBe(false);
    expect(canNestInto(g, 'c', 'b')).toBe(false);
    expect(planProjectDrop(g, 'c', 'b', 'nest')).toEqual([]);
  });

  it('un-nests when dropped between top-level groups', () => {
    const g = tree([project('a', { sort_order: 0 }), project('b', { sort_order: 1 }), project('n', { parent_project_id: 'a' })]);
    const changes = planProjectDrop(g, 'n', 'b', 'before');
    expect(changes.find((c) => c.id === 'n')?.fields).toEqual({ sort_order: 1, parent_project_id: null });
  });
});

describe('dropModeFromOffset', () => {
  it('splits a header into before / nest / after', () => {
    expect(dropModeFromOffset(2, 20, true)).toBe('before');
    expect(dropModeFromOffset(10, 20, true)).toBe('nest');
    expect(dropModeFromOffset(18, 20, true)).toBe('after');
    expect(dropModeFromOffset(10, 20, false)).toBe('after');
  });
});
