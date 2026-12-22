// Pure grouping/sorting for the session sidebar tree.
//
// Root sessions only. Layout (tree mode):
//   Pinned   — pinned, non-archived sessions across all projects
//   Projects — one group per project, ordered by latest activity (or name),
//              each showing its `limit` most recent unpinned sessions
//   Archived — archived sessions, only when `showArchived` is on
// While searching, results are a flat recency-ordered list.

import type { ProjectRecord, SessionRecord } from '../api/types';

export type SidebarSort = 'recent' | 'name';
export type SidebarFilter = 'all' | 'active' | 'unread';

export const GROUP_LIMIT = 6;

export interface SidebarEntry {
  session: SessionRecord;
  projectName: string;
}

export interface ProjectGroupModel {
  project: ProjectRecord;
  /** Sessions to render (limited unless the group is in `seeAll`). */
  visible: SessionRecord[];
  /** Unpinned, unarchived sessions in the project. */
  total: number;
  /** Sessions hidden behind "See all". */
  hidden: number;
  /** Whether the group is showing everything because of `seeAll`. */
  showingAll: boolean;
  /** Latest `updated_at` (ms) across the project's live sessions; 0 if none. */
  lastActivity: number;
}

export type SidebarModel =
  | { kind: 'search'; results: SidebarEntry[] }
  | { kind: 'tree'; pinned: SidebarEntry[]; groups: ProjectGroupModel[]; archived: SidebarEntry[] };

export interface SidebarModelInput {
  sessions: readonly SessionRecord[];
  projects: readonly ProjectRecord[];
  query?: string;
  sort?: SidebarSort;
  filter?: SidebarFilter;
  isUnread?: (session: SessionRecord) => boolean;
  showArchived?: boolean;
  seeAll?: ReadonlySet<string>;
  limit?: number;
}

const time = (iso: string | null | undefined): number => {
  const value = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(value) ? 0 : value;
};

export const isPinned = (s: SessionRecord): boolean => !!s.pinned_at;
export const isArchived = (s: SessionRecord): boolean => !!s.archived_at;

/** True when a session should be hidden from the main sidebar and workspace lists. */
export function isHiddenSession(session: Pick<SessionRecord, 'owner_session_id' | 'hidden'>): boolean {
  return session.hidden === true || (Boolean(session.owner_session_id) && session.hidden !== false);
}

/** True when `session` should be hidden because it is explicitly hidden or attached to a present owner session. */
export function isAttachedSession(
  session: Pick<SessionRecord, 'owner_session_id' | 'hidden'>,
  sessionIds: ReadonlySet<string>,
): boolean {
  if (session.hidden === true) return true;
  return Boolean(session.owner_session_id && session.hidden !== false && sessionIds.has(session.owner_session_id));
}

const byRecency = (a: SessionRecord, b: SessionRecord) => time(b.updated_at) - time(a.updated_at);

function placeholderProject(id: string): ProjectRecord {
  return { id, name: 'Unknown project', path: '', created_at: '' };
}

export function buildSidebarModel(input: SidebarModelInput): SidebarModel {
  const { projects, sort = 'recent', filter = 'all', isUnread, showArchived = false, seeAll = new Set<string>(), limit = GROUP_LIMIT } = input;
  const projectById = new Map(projects.map((p) => [p.id, p]));
  const nameOf = (id: string) => projectById.get(id)?.name ?? 'Unknown project';
  const matchesFilter = (s: SessionRecord) => {
    if (filter === 'active') return s.status === 'running';
    if (filter === 'unread') return isUnread?.(s) ?? false;
    return true;
  };
  const sessionIds = new Set(input.sessions.map((s) => s.id));
  const roots = input.sessions.filter((s) => !s.parent_session_id && !isAttachedSession(s, sessionIds) && matchesFilter(s));
  const entry = (session: SessionRecord): SidebarEntry => ({ session, projectName: nameOf(session.project_id) });

  const term = (input.query ?? '').trim().toLowerCase();
  if (term) {
    const results = roots
      .filter((s) => showArchived || !isArchived(s))
      .filter((s) => (s.title ?? '').toLowerCase().includes(term) || nameOf(s.project_id).toLowerCase().includes(term))
      .sort(byRecency)
      .map(entry);
    return { kind: 'search', results };
  }

  const live = roots.filter((s) => !isArchived(s));
  const pinned = live
    .filter(isPinned)
    .sort((a, b) => time(b.pinned_at) - time(a.pinned_at) || byRecency(a, b))
    .map(entry);

  const lastActivity = new Map<string, number>();
  const unpinnedByProject = new Map<string, SessionRecord[]>();
  for (const s of live) {
    lastActivity.set(s.project_id, Math.max(lastActivity.get(s.project_id) ?? 0, time(s.updated_at)));
    if (isPinned(s)) continue;
    const list = unpinnedByProject.get(s.project_id) ?? [];
    list.push(s);
    unpinnedByProject.set(s.project_id, list);
  }

  const groupProjects = filter === 'all' ? [...projects] : projects.filter((p) => (unpinnedByProject.get(p.id)?.length ?? 0) > 0);
  for (const id of unpinnedByProject.keys()) if (!projectById.has(id)) groupProjects.push(placeholderProject(id));

  const groups = groupProjects.map((project): ProjectGroupModel => {
    const all = (unpinnedByProject.get(project.id) ?? []).sort(byRecency);
    const showingAll = seeAll.has(project.id);
    const visible = showingAll ? all : all.slice(0, limit);
    return {
      project,
      visible,
      total: all.length,
      hidden: all.length - visible.length,
      showingAll,
      lastActivity: lastActivity.get(project.id) ?? 0,
    };
  });

  groups.sort((a, b) => {
    if (sort === 'name') return a.project.name.localeCompare(b.project.name, undefined, { sensitivity: 'base' });
    return b.lastActivity - a.lastActivity || a.project.name.localeCompare(b.project.name);
  });

  const archived = showArchived ? roots.filter(isArchived).sort(byRecency).map(entry) : [];
  return { kind: 'tree', pinned, groups, archived };
}
