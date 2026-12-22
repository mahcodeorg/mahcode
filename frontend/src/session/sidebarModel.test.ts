import { describe, expect, it } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../api/types';
import { buildSidebarModel, GROUP_LIMIT, type SidebarModel } from './sidebarModel';

const project = (id: string, name: string): ProjectRecord => ({ id, name, path: `/code/${name}`, created_at: '2026-01-01T00:00:00Z' });

let seq = 0;
function session(projectId: string, minute: number, extra: Partial<SessionRecord> = {}): SessionRecord {
  seq += 1;
  const at = new Date(Date.UTC(2026, 10, 1, 0, minute)).toISOString();
  return {
    id: `s${seq}`,
    project_id: projectId,
    parent_session_id: null,
    agent: 'Code',
    title: `Session ${seq}`,
    status: 'idle',
    created_at: at,
    updated_at: at,
    ...extra,
  };
}

function tree(model: SidebarModel) {
  if (model.kind !== 'tree') throw new Error('expected tree');
  return model;
}

const projects = [project('a', 'alpha'), project('b', 'bravo'), project('c', 'charlie')];

describe('buildSidebarModel', () => {
  it('orders project groups by most recent activity and sessions by recency', () => {
    const sessions = [session('a', 1), session('b', 5), session('a', 3), session('c', 2)];
    const model = tree(buildSidebarModel({ sessions, projects }));
    expect(model.groups.map((g) => g.project.id)).toEqual(['b', 'a', 'c']);
    expect(model.groups[1]!.visible.map((s) => s.updated_at)).toEqual([sessions[2]!.updated_at, sessions[0]!.updated_at]);
  });

  it('sorts groups by name when requested', () => {
    const sessions = [session('c', 9), session('a', 1)];
    const model = tree(buildSidebarModel({ sessions, projects, sort: 'name' }));
    expect(model.groups.map((g) => g.project.name)).toEqual(['alpha', 'bravo', 'charlie']);
  });

  it('puts pinned sessions first and removes them from their project group', () => {
    const pinned = session('a', 1, { pinned_at: '2026-11-02T00:00:00Z' });
    const other = session('a', 2);
    const model = tree(buildSidebarModel({ sessions: [pinned, other], projects }));
    expect(model.pinned.map((e) => e.session.id)).toEqual([pinned.id]);
    expect(model.pinned[0]!.projectName).toBe('alpha');
    expect(model.groups.find((g) => g.project.id === 'a')?.visible.map((s) => s.id)).toEqual([other.id]);
  });

  it('limits groups to six sessions with a see-all count, and expands in place', () => {
    const sessions = Array.from({ length: 9 }, (_, i) => session('a', i));
    const limited = tree(buildSidebarModel({ sessions, projects })).groups[0]!;
    expect(limited.visible).toHaveLength(GROUP_LIMIT);
    expect(limited.total).toBe(9);
    expect(limited.hidden).toBe(3);
    expect(limited.showingAll).toBe(false);
    const expanded = tree(buildSidebarModel({ sessions, projects, seeAll: new Set(['a']) })).groups[0]!;
    expect(expanded.visible).toHaveLength(9);
    expect(expanded.hidden).toBe(0);
    expect(expanded.showingAll).toBe(true);
  });

  it('hides archived sessions unless showArchived, then lists them in an archived group', () => {
    const archived = session('a', 5, { archived_at: '2026-11-03T00:00:00Z', pinned_at: '2026-11-02T00:00:00Z' });
    const live = session('a', 1);
    const hidden = tree(buildSidebarModel({ sessions: [archived, live], projects }));
    expect(hidden.archived).toEqual([]);
    expect(hidden.pinned).toEqual([]);
    expect(hidden.groups[0]!.visible.map((s) => s.id)).toEqual([live.id]);
    const shown = tree(buildSidebarModel({ sessions: [archived, live], projects, showArchived: true }));
    expect(shown.archived.map((e) => e.session.id)).toEqual([archived.id]);
    expect(shown.groups[0]!.visible.map((s) => s.id)).toEqual([live.id]);
  });

  it('ignores subagent sessions and treats missing fields as not pinned/archived', () => {
    const root = session('b', 1);
    const child = session('b', 2, { parent_session_id: root.id });
    const model = tree(buildSidebarModel({ sessions: [root, child], projects }));
    expect(model.pinned).toEqual([]);
    expect(model.groups[0]!.visible.map((s) => s.id)).toEqual([root.id]);
  });

  it('flattens search results across projects matching title or project name', () => {
    const a = session('a', 1, { title: 'Fix login bug' });
    const b = session('b', 3, { title: 'Refactor' });
    const c = session('c', 2, { title: 'Docs' });
    const archived = session('a', 4, { title: 'Old login', archived_at: '2026-11-03T00:00:00Z' });
    const byTitle = buildSidebarModel({ sessions: [a, b, c, archived], projects, query: ' LOGIN ' });
    expect(byTitle).toEqual({ kind: 'search', results: [{ session: a, projectName: 'alpha' }] });
    const byProject = buildSidebarModel({ sessions: [a, b, c], projects, query: 'bra' });
    expect(byProject.kind === 'search' && byProject.results.map((e) => e.session.id)).toEqual([b.id]);
    const withArchived = buildSidebarModel({ sessions: [a, archived], projects, query: 'login', showArchived: true });
    expect(withArchived.kind === 'search' && withArchived.results.map((e) => e.session.id)).toEqual([archived.id, a.id]);
  });

  it('groups sessions of unknown projects under a placeholder', () => {
    const orphan = session('zzz', 1);
    const model = tree(buildSidebarModel({ sessions: [orphan], projects: [] }));
    expect(model.groups.map((g) => [g.project.id, g.project.name])).toEqual([['zzz', 'Unknown project']]);
  });

  it('filters to active (running) sessions and omits empty project groups', () => {
    const running = session('a', 2, { status: 'running' });
    const idle = session('b', 3, { status: 'idle' });
    const pinnedRunning = session('c', 1, { status: 'running', pinned_at: '2026-11-02T00:00:00Z' });
    const model = tree(buildSidebarModel({ sessions: [running, idle, pinnedRunning], projects, filter: 'active' }));
    expect(model.pinned.map((e) => e.session.id)).toEqual([pinnedRunning.id]);
    expect(model.groups.map((g) => g.project.id)).toEqual(['a']);
    expect(model.groups[0]!.visible.map((s) => s.id)).toEqual([running.id]);
  });

  it('filters to unread sessions using isUnread and applies filter to search results', () => {
    const unread = session('a', 2, { title: 'Fix auth' });
    const read = session('b', 3, { title: 'Fix tests' });
    const model = tree(
      buildSidebarModel({
        sessions: [unread, read],
        projects,
        filter: 'unread',
        isUnread: (s) => s.id === unread.id,
      }),
    );
    expect(model.groups.map((g) => g.project.id)).toEqual(['a']);
    expect(model.groups[0]!.visible.map((s) => s.id)).toEqual([unread.id]);

    const search = buildSidebarModel({
      sessions: [unread, read],
      projects,
      query: 'Fix',
      filter: 'unread',
      isUnread: (s) => s.id === unread.id,
    });
    expect(search).toEqual({ kind: 'search', results: [{ session: unread, projectName: 'alpha' }] });
  });

  it('hides attached sessions when their owner exists and shows them when owner is missing', () => {
    const owner = session('a', 1);
    const attached = session('a', 2, { owner_session_id: owner.id, pinned_at: '2026-11-02T00:00:00Z' });
    const orphanAttached = session('b', 3, { owner_session_id: 'missing-owner' });

    const withOwner = tree(buildSidebarModel({ sessions: [owner, attached, orphanAttached], projects }));
    expect(withOwner.pinned).toEqual([]);
    expect(withOwner.groups.find((g) => g.project.id === 'a')?.visible.map((s) => s.id)).toEqual([owner.id]);
    expect(withOwner.groups.find((g) => g.project.id === 'b')?.visible.map((s) => s.id)).toEqual([orphanAttached.id]);

    const withoutOwner = tree(buildSidebarModel({ sessions: [attached], projects }));
    expect(withoutOwner.pinned.map((e) => e.session.id)).toEqual([attached.id]);
  });

  it('shows attached sessions with hidden=false and hides those with hidden=true', () => {
    const owner = session('a', 1);
    const visibleAttached = session('a', 2, { owner_session_id: owner.id, hidden: false });
    const hiddenAttached = session('a', 3, { owner_session_id: owner.id, hidden: true });

    const model = tree(buildSidebarModel({ sessions: [owner, visibleAttached, hiddenAttached], projects }));
    const visibleIds = model.groups.find((g) => g.project.id === 'a')?.visible.map((s) => s.id) ?? [];
    expect(visibleIds).toContain(owner.id);
    expect(visibleIds).toContain(visibleAttached.id);
    expect(visibleIds).not.toContain(hiddenAttached.id);
  });
});
