import { describe, expect, it } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../api/types';
import { DEFAULT_UI_PREFS, type SidebarPrefs, type UiStateDocument } from '../api/uiState';
import type { WorkspaceRecord } from '../api/workspaces';
import { splitVisible } from '../components/sidebar/sessionListModel';
import { workspaceSiblings } from '../components/sidebar/workspaceSiblings';
import { applyUiStateRemote, defaultUiStateDocument } from '../store/sidebarPrefs';
import { planWorkspaceMove } from './workspaceOrder';
import { buildSidebarTree } from './workspaceTreeModel';

const project: ProjectRecord = { id: 'p1', name: 'p', path: '/p', created_at: '2026-12-01T00:00:00Z' };

const at = (day: number) => `2026-12-${String(day).padStart(2, '0')}T00:00:00Z`;

function ws(id: string, day: number, extra: Partial<WorkspaceRecord> = {}): WorkspaceRecord {
  return {
    id, project_id: 'p1', path: `/${id}`, kind: 'managed', name: id, display_name: null, base_ref: null,
    parent_workspace_id: null, created_by_session_id: null, note: '', setup_state: 'none', pinned_at: null,
    archived_at: null, sort_order: null, last_activity_at: at(day), created_at: at(day), git: null, ...extra,
  };
}

function session(id: string, day: number, extra: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id, project_id: 'p1', workspace_id: 'a', parent_session_id: null, agent: 'coder', title: id,
    status: 'idle', selected_model: null, created_at: at(day), updated_at: at(day), ...extra,
  };
}

const workspaces = [ws('a', 1), ws('b', 2), ws('c', 3)];
const sessions = [session('s1', 1), session('s2', 2), session('s3', 3)];

/** What running, finishing and reading work changes on records. */
const busyWorkspaces = [ws('a', 1, { last_activity_at: at(28) }), ws('b', 2), ws('c', 3)];
const busySessions = [
  session('s1', 1, { status: 'running', updated_at: at(28), unread: true, attention: 'question' }),
  session('s2', 2, { status: 'faulted', updated_at: at(27) }),
  session('s3', 3, { unread: false }),
];

function shape(w: WorkspaceRecord[], s: SessionRecord[], prefs: Partial<SidebarPrefs> = {}) {
  const [group] = buildSidebarTree([project], w, s, { ...DEFAULT_UI_PREFS.sidebar, ...prefs });
  return {
    workspaces: group!.workspaces.map((n) => n.workspace.id),
    sessions: group!.workspaces.flatMap((n) => n.sessions.map((x) => x.id)),
  };
}

describe('Projects view order', () => {
  it.each(['manual', 'name'] as const)('holds still under %s through opening, reading and running', (sort) => {
    const before = shape(workspaces, sessions, { sort });
    expect(shape(busyWorkspaces, busySessions, { sort })).toEqual(before);
    expect(before.sessions).toEqual(['s3', 's2', 's1']);
  });

  it('moves rows with activity only under recent', () => {
    expect(shape(busyWorkspaces, busySessions, { sort: 'recent' })).toEqual({
      workspaces: ['a', 'c', 'b'],
      sessions: ['s1', 's2', 's3'],
    });
  });

  it('puts pinned first, then never-arranged newest first, then the arranged order', () => {
    const list = [
      ws('old', 1, { sort_order: 1 }),
      ws('kept', 2, { sort_order: 0 }),
      ws('new', 4),
      ws('newer', 5),
      ws('pin', 1, { pinned_at: at(2), sort_order: 9 }),
    ];
    expect(shape(list, []).workspaces).toEqual(['pin', 'newer', 'new', 'kept', 'old']);
    expect(shape([ws('y', 1), ws('x', 1)], []).workspaces).toEqual(['x', 'y']);
  });

  it('keeps the order inside a status group', () => {
    const groups = buildSidebarTree([project], workspaces, [], { ...DEFAULT_UI_PREFS.sidebar, group_by: 'status' });
    expect(groups[0]!.workspaces.map((n) => n.workspace.id)).toEqual(['c', 'b', 'a']);
  });

  it('plans a move across the whole project, hidden workspaces included', () => {
    const archived = ws('h', 2, { archived_at: at(9) });
    expect(planWorkspaceMove([ws('a', 1), archived, ws('c', 3)], { id: 'a', targetId: 'c', place: 'before' })).toEqual([
      { id: 'a', sort_order: 0 },
      { id: 'c', sort_order: 1 },
      { id: 'h', sort_order: 2 },
    ]);
  });

  it('never moves a workspace across the pinned block', () => {
    const groups = buildSidebarTree([project], [ws('p', 1, { pinned_at: at(2) }), ...workspaces], [], DEFAULT_UI_PREFS.sidebar);
    expect(workspaceSiblings(groups)).toEqual([['p'], ['c', 'b', 'a']]);
  });

  it('keeps later rows that need a look visible, in list order', () => {
    const rows = [1, 2, 3, 4, 5, 6];
    const folded = splitVisible(rows, false, (n) => n === 5);
    expect(folded).toEqual({ visible: [1, 2, 3, 5], hiddenCount: 2, canCollapse: false });
  });

  it('turns a stored smart sort into manual', () => {
    const stored = defaultUiStateDocument();
    const remote = {
      ...stored,
      revision: 2,
      prefs: { ...stored.prefs, sidebar: { ...stored.prefs.sidebar, sort: 'smart' } },
    } as unknown as UiStateDocument;
    expect(applyUiStateRemote(stored, remote).prefs.sidebar.sort).toBe('manual');
    expect(stored.prefs.sidebar.sort).toBe('manual');
  });
});
