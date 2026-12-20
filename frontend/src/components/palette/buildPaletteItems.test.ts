import { describe, expect, it, vi } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { buildPaletteItems } from './buildPaletteItems';

function makeProject(overrides: Partial<ProjectRecord> = {}): ProjectRecord {
  return { id: 'p1', path: '/repo/mahcode', name: 'mahcode', created_at: '2026-01-01T00:00:00Z', ...overrides };
}

function makeWorkspace(overrides: Partial<WorkspaceRecord> = {}): WorkspaceRecord {
  return {
    id: 'w1',
    project_id: 'p1',
    path: '/repo/mahcode',
    kind: 'managed',
    name: 'alpha-ws',
    display_name: null,
    base_ref: 'main',
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'ok',
    pinned_at: null,
    archived_at: null,
    sort_order: null,
    last_activity_at: '2026-01-01T10:00:00Z',
    created_at: '2026-01-01T00:00:00Z',
    git: { branch: 'feat/alpha', ahead: 0, behind: 0, dirty_files: 0, insertions: 0, deletions: 0 },
    ...overrides,
  };
}

function makeSession(overrides: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id: 's1',
    project_id: 'p1',
    parent_session_id: null,
    agent: 'coder',
    title: 'Initial session',
    status: 'idle',
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T10:00:00Z',
    ...overrides,
  };
}

describe('buildPaletteItems (§5.4)', () => {
  it('sorts workspaces by last_activity_at descending and falls back detail to project name', () => {
    const items = buildPaletteItems({
      projects: [makeProject({ id: 'p1', name: 'mahcode' })],
      workspaces: [
        makeWorkspace({ id: 'w-old', name: 'old', last_activity_at: '2026-01-01T08:00:00Z' }),
        makeWorkspace({ id: 'w-new', name: 'new', display_name: 'Newest', last_activity_at: '2026-01-01T12:00:00Z', git: null }),
      ],
      sessions: [],
      onSelectWorkspace: vi.fn(),
      onSelectSession: vi.fn(),
    });

    expect(items.map((item) => item.id)).toEqual(['workspace:w-new', 'workspace:w-old']);
    expect(items[0]?.label).toBe('Newest');
    expect(items[0]?.detail).toBe('mahcode');
    expect(items[1]?.label).toBe('old');
    expect(items[1]?.detail).toBe('feat/alpha');
  });

  it('sorts sessions by updated_at descending and uses workspace label or project name as detail', () => {
    const items = buildPaletteItems({
      projects: [makeProject({ id: 'p1', name: 'mahcode' })],
      workspaces: [makeWorkspace({ id: 'w1', name: 'ws-slug', display_name: 'UI Work' })],
      sessions: [
        makeSession({ id: 's-old', title: 'Old', updated_at: '2026-01-01T09:00:00Z' }),
        makeSession({
          id: 's-new',
          title: 'New',
          workspace_id: 'w1',
          updated_at: '2026-01-01T15:00:00Z',
        }),
      ],
      onSelectWorkspace: vi.fn(),
      onSelectSession: vi.fn(),
    });

    const sessionItems = items.filter((item) => item.section === 'sessions');
    expect(sessionItems.map((item) => item.id)).toEqual(['session:s-new', 'session:s-old']);
    expect(sessionItems[0]?.detail).toBe('UI Work');
    expect(sessionItems[1]?.detail).toBe('mahcode');
  });

  it('excludes hidden projects and omits projects section when onSelectProject is absent', () => {
    const projects = [
      makeProject({ id: 'p-vis', name: 'visible', hidden_at: null }),
      makeProject({ id: 'p-hid', name: 'hidden', hidden_at: '2026-01-02T00:00:00Z' }),
    ];

    const withoutHandler = buildPaletteItems({
      projects,
      workspaces: [],
      sessions: [],
      onSelectWorkspace: vi.fn(),
      onSelectSession: vi.fn(),
    });
    expect(withoutHandler.filter((item) => item.section === 'projects')).toEqual([]);

    const onSelectProject = vi.fn();
    const withHandler = buildPaletteItems({
      projects,
      workspaces: [],
      sessions: [],
      onSelectWorkspace: vi.fn(),
      onSelectSession: vi.fn(),
      onSelectProject,
    });
    const projectItems = withHandler.filter((item) => item.section === 'projects');
    expect(projectItems.map((item) => item.label)).toEqual(['visible']);
    projectItems[0]?.onSelect(false);
    expect(onSelectProject).toHaveBeenCalledWith('p-vis');
  });

  it('routes openInSplit for workspaces and sessions and includes only provided actions', () => {
    const onSelectWorkspace = vi.fn();
    const onSelectSession = vi.fn();
    const onNewWorkspace = vi.fn();
    const onOpenSettings = vi.fn();

    const items = buildPaletteItems({
      projects: [makeProject()],
      workspaces: [makeWorkspace({ id: 'w1' })],
      sessions: [
        makeSession({ id: 's1', workspace_id: 'w1' }),
        makeSession({ id: 's2', workspace_id: undefined, updated_at: '2026-01-01T09:00:00Z' }),
      ],
      onSelectWorkspace,
      onSelectSession,
      onNewWorkspace,
      onOpenSettings,
    });

    items.find((i) => i.id === 'workspace:w1')?.onSelect(true);
    expect(onSelectWorkspace).toHaveBeenCalledWith('w1', true);

    items.find((i) => i.id === 'session:s1')?.onSelect(true);
    expect(onSelectSession).toHaveBeenCalledWith('s1', 'w1', true);

    items.find((i) => i.id === 'session:s2')?.onSelect(false);
    expect(onSelectSession).toHaveBeenCalledWith('s2', null, false);

    const actions = items.filter((i) => i.section === 'actions');
    expect(actions.map((a) => a.label)).toEqual(['New workspace', 'Settings']);
    actions[0]?.onSelect(false);
    actions[1]?.onSelect(false);
    expect(onNewWorkspace).toHaveBeenCalledTimes(1);
    expect(onOpenSettings).toHaveBeenCalledTimes(1);
  });
});
