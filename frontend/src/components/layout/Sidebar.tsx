import { clsx } from 'clsx';
import { Archive, FolderPlus, ListFilter, PanelLeftClose, Pin, RefreshCw, Settings, Trash2, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent, type ReactNode } from 'react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { ConnectionState } from '../../api/ws';
import { copyText } from '../../lib/clipboard';
import { loadFeatures } from '../../lib/features';
import { projectSessionStats } from '../../session/projectActions';
import { buildSidebarModel, type SidebarFilter } from '../../session/sidebarModel';
import type { AuthView } from '../../session/useAuthState';
import { authStatusText } from '../servers/AuthNotice';
import { browserStore, type ServerConfig } from '../../store/servers';
import { loadSidebarPrefs, saveSidebarPrefs, toggleCollapsed, toggleFavorite, type SidebarPrefs } from '../../store/sidebarPrefs';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from '../ui/Menu';
import { Spinner } from '../ui/primitives';
import { toast } from '../ui/Toast';
import { navRowClass, PrimaryNav } from './sidebar/PrimaryNav';
import { visibleNavItems } from './sidebar/navItems';
import { ProjectGroup } from './sidebar/ProjectGroup';
import type { RowHandlers } from './sidebar/rowHandlers';
import { applyRowClickSelection, EMPTY_SELECTION, type SelectionState } from './sidebar/selection';
import { BulkDeleteSessionsDialog } from './sidebar/SessionMenu';
import { SessionRow } from './sidebar/SessionRow';

export function Sidebar({
  serverTabs,
  server,
  version,
  connection,
  auth,
  projects,
  sessions,
  loading,
  error,
  activeId,
  handlers,
  creatingIn,
  onNew,
  onNewProject,
  onNewInProject,
  onRemoveProject,
  onRefresh,
  onSwitchServer,
  onCollapse,
  onAutomations,
  automationsActive,
}: {
  /** Desktop server tab strip, rendered above the primary nav. */
  serverTabs?: ReactNode;
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  /** Token rejected / throttled state; overrides the connection label. */
  auth?: AuthView;
  projects: ProjectRecord[];
  sessions: SessionRecord[];
  loading: boolean;
  error: string | null;
  activeId: string | null;
  handlers: RowHandlers;
  /** Project id a "+" session creation is in flight for. */
  creatingIn: string | null;
  onNew: () => void;
  onNewProject: () => void;
  onNewInProject: (projectId: string) => void;
  /** Delete a project and its sessions; resolves true on success. */
  onRemoveProject: (project: ProjectRecord) => Promise<boolean>;
  onRefresh: () => void;
  onSwitchServer: () => void;
  onCollapse: () => void;
  /** Open the Automations view in the main pane. */
  onAutomations: () => void;
  /** The Automations view is showing (nav item highlighted). */
  automationsActive?: boolean;
}) {
  const store = useMemo(() => browserStore(), []);
  const features = useMemo(() => loadFeatures(store), [store]);
  const [query, setQuery] = useState('');
  const [searchOpen, setSearchOpen] = useState(false);
  const searching = searchOpen || query.trim() !== '';
  const navItems = visibleNavItems({
    features,
    onNew,
    onSearch: () => setSearchOpen(true),
    onAutomations,
  });
  const closeSearch = () => {
    setQuery('');
    setSearchOpen(false);
  };
  const [prefs, setPrefs] = useState<SidebarPrefs>(() => loadSidebarPrefs(store, server.id));
  const [filter, setFilter] = useState<SidebarFilter>('all');
  const [seeAll, setSeeAll] = useState<ReadonlySet<string>>(() => new Set());
  const [sortOpen, setSortOpen] = useState(false);
  const sortRef = useRef<HTMLButtonElement>(null);
  const [selection, setSelection] = useState<SelectionState>(EMPTY_SELECTION);
  const [confirmBulkDelete, setConfirmBulkDelete] = useState(false);
  const [, setTick] = useState(0);

  // Re-render periodically so relative times stay current.
  useEffect(() => {
    const timer = setInterval(() => setTick((t) => t + 1), 30_000);
    return () => clearInterval(timer);
  }, []);

  const updatePrefs = (next: SidebarPrefs) => {
    setPrefs(next);
    saveSidebarPrefs(store, server.id, next);
  };

  const { activeCount, unreadCount, projectBadges } = useMemo(() => {
    let active = 0;
    let unread = 0;
    const badges = new Map<string, { running: number; unread: number }>();
    for (const s of sessions) {
      if (s.parent_session_id || s.archived_at) continue;
      const isRun = s.status === 'running';
      const isUnr = handlers.isUnread(s);
      if (isRun) active += 1;
      if (isUnr) unread += 1;
      if (isRun || isUnr) {
        const cur = badges.get(s.project_id) ?? { running: 0, unread: 0 };
        if (isRun) cur.running += 1;
        if (isUnr) cur.unread += 1;
        badges.set(s.project_id, cur);
      }
    }
    return { activeCount: active, unreadCount: unread, projectBadges: badges };
  }, [sessions, handlers]);

  const favorites = useMemo(() => new Set(prefs.favorites), [prefs.favorites]);

  const model = useMemo(
    () =>
      buildSidebarModel({
        sessions,
        projects,
        query,
        sort: prefs.sort,
        filter,
        isUnread: handlers.isUnread,
        showArchived: prefs.showArchived,
        seeAll,
        favorites,
      }),
    [sessions, projects, query, prefs.sort, filter, handlers.isUnread, prefs.showArchived, seeAll, favorites],
  );

  const orderedIds = useMemo(() => {
    const ids: string[] = [];
    const seen = new Set<string>();
    const push = (id: string) => {
      if (seen.has(id)) return;
      seen.add(id);
      ids.push(id);
    };
    if (model.kind === 'search') {
      for (const r of model.results) push(r.session.id);
    } else {
      for (const p of model.pinned) push(p.session.id);
      for (const g of model.groups) {
        if (prefs.collapsed.includes(g.project.id)) continue;
        for (const s of g.visible) push(s.id);
      }
      for (const a of model.archived) push(a.session.id);
    }
    return ids;
  }, [model, prefs.collapsed]);

  // Prune selection when sessions are removed.
  useEffect(() => {
    if (selection.selected.size === 0) return;
    const existing = new Set(sessions.map((s) => s.id));
    let changed = false;
    const next = new Set<string>();
    for (const id of selection.selected) {
      if (existing.has(id)) next.add(id);
      else changed = true;
    }
    if (changed) setSelection((prev) => ({ ...prev, selected: next }));
  }, [sessions, selection.selected.size]);

  // Escape clears multi-selection.
  useEffect(() => {
    if (selection.selected.size === 0) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setSelection((prev) => ({ ...prev, selected: new Set() }));
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [selection.selected.size]);

  const onRowClick = useCallback(
    (id: string, event: MouseEvent) => {
      const next = applyRowClickSelection(
        selection,
        id,
        orderedIds,
        { shiftKey: event.shiftKey, metaKey: event.metaKey, ctrlKey: event.ctrlKey },
        activeId,
      );
      if (next !== null) {
        event.preventDefault();
        setSelection(next);
        return;
      }
      setSelection({ selected: new Set(), anchor: id });
      handlers.select(id);
    },
    [selection, orderedIds, activeId, handlers],
  );

  const selectedSessions = useMemo(
    () => sessions.filter((s) => selection.selected.has(s.id)),
    [sessions, selection.selected],
  );

  const confirmBulkRemove = () => {
    for (const s of selectedSessions) handlers.remove(s);
    setConfirmBulkDelete(false);
    setSelection(EMPTY_SELECTION);
  };

  const toggleSeeAll = (projectId: string) =>
    setSeeAll((current) => {
      const next = new Set(current);
      if (next.has(projectId)) next.delete(projectId);
      else next.add(projectId);
      return next;
    });

  const copyPath = (path: string) => void copyText(path).then((ok) => toast(ok ? 'Path copied' : 'Could not copy path', ok ? 'info' : 'error'));

  return (
    <div className="pt-safe flex min-h-0 w-full flex-col">
      {serverTabs}
      <div className="flex items-start gap-1 px-2 pb-2 pt-2">
        <div className="min-w-0 flex-1">
          <PrimaryNav
            items={navItems}
            searching={searching}
            query={query}
            onQuery={setQuery}
            onCloseSearch={closeSearch}
            activeId={automationsActive ? 'automations' : null}
          />
        </div>
        <SmallIconButton label="Hide sidebar" onClick={onCollapse}>
          <PanelLeftClose className="h-4 w-4" />
        </SmallIconButton>
      </div>

      <nav className="scroll-thin min-h-0 flex-1 overflow-y-auto px-2 pb-3" aria-label="Sessions">
        {model.kind === 'tree' && (
          <>
            <div className="mt-1 flex items-center justify-between py-0.5 pl-2.5 pr-1">
              <h2 className="text-[12px] font-normal text-faint">Projects</h2>
              <div className="flex items-center">
                <SmallIconButton label="Sort and filter" onClick={() => setSortOpen((open) => !open)} buttonRef={sortRef} expanded={sortOpen}>
                  <ListFilter className="h-4 w-4" />
                </SmallIconButton>
                <SmallIconButton label="New project" onClick={onNewProject}>
                  <FolderPlus className="h-4 w-4" />
                </SmallIconButton>
              </div>
            </div>
            <div className="mb-1.5 flex items-center gap-1 px-2" role="group" aria-label="Filter sessions">
              {(
                [
                  { id: 'all', label: 'All', count: 0 },
                  { id: 'active', label: 'Active', count: activeCount },
                  { id: 'unread', label: 'Unread', count: unreadCount },
                ] as const
              ).map((chip) => {
                const selectedChip = filter === chip.id;
                return (
                  <button
                    key={chip.id}
                    type="button"
                    aria-pressed={selectedChip}
                    onClick={() => setFilter(chip.id)}
                    className={clsx(
                      'inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium transition-colors',
                      selectedChip ? 'bg-raised text-fg' : 'text-faint hover:bg-raised/50 hover:text-fg',
                    )}
                  >
                    <span>{chip.label}</span>
                    {chip.count > 0 && (
                      <span className={clsx('tabular-nums text-[10px]', selectedChip ? 'text-accent' : 'text-faint/80')}>{chip.count}</span>
                    )}
                  </button>
                );
              })}
            </div>
          </>
        )}
        {sortOpen && (
          <Menu anchorRef={sortRef} onClose={() => setSortOpen(false)} label="Sort and filter">
            <MenuLabel>Sort projects by</MenuLabel>
            <MenuItem checked={prefs.sort === 'recent'} onSelect={() => updatePrefs({ ...prefs, sort: 'recent' })}>
              Recent activity
            </MenuItem>
            <MenuItem checked={prefs.sort === 'name'} onSelect={() => updatePrefs({ ...prefs, sort: 'name' })}>
              Name
            </MenuItem>
            <MenuSeparator />
            <MenuItem checked={prefs.showArchived} onSelect={() => updatePrefs({ ...prefs, showArchived: !prefs.showArchived })}>
              Show archived
            </MenuItem>
          </Menu>
        )}

        {loading && (
          <div className="flex justify-center py-6 text-muted">
            <Spinner />
          </div>
        )}
        {error && (
          <div className="mx-1 rounded-lg border border-danger/30 bg-danger/5 p-3 text-xs text-danger">
            {error}
            <button type="button" className="mt-1 block underline" onClick={onRefresh}>
              Retry
            </button>
          </div>
        )}

        {model.kind === 'search' ? (
          <>
            <SectionLabel>Results</SectionLabel>
            {model.results.length === 0 ? (
              <p className="px-3 py-6 text-center text-sm text-muted">No matching sessions</p>
            ) : (
              <ul className="space-y-px">
                {model.results.map(({ session, projectName }) => (
                  <SessionRow
                    key={session.id}
                    session={session}
                    active={session.id === activeId}
                    selected={selection.selected.has(session.id)}
                    selectedCount={selection.selected.size}
                    onRowClick={onRowClick}
                    onBulkDelete={() => setConfirmBulkDelete(true)}
                    handlers={handlers}
                    suffix={projectName}
                    dimmed={!!session.archived_at}
                    indent={false}
                  />
                ))}
              </ul>
            )}
          </>
        ) : (
          <ul>
            {model.pinned.length > 0 && (
              <li className="mb-1">
                <SectionLabel icon={<Pin className="h-3.5 w-3.5" />}>Pinned</SectionLabel>
                <ul className="space-y-px">
                  {model.pinned.map(({ session, projectName }) => (
                    <SessionRow
                      key={session.id}
                      session={session}
                      active={session.id === activeId}
                      selected={selection.selected.has(session.id)}
                      selectedCount={selection.selected.size}
                      onRowClick={onRowClick}
                      onBulkDelete={() => setConfirmBulkDelete(true)}
                      handlers={handlers}
                      suffix={projectName}
                    />
                  ))}
                </ul>
              </li>
            )}
            {model.groups.map((group) => {
              const badge = projectBadges.get(group.project.id);
              return (
                <ProjectGroup
                  key={group.project.id}
                  group={group}
                  collapsed={prefs.collapsed.includes(group.project.id)}
                  favorite={group.favorite}
                  activeId={activeId}
                  selectedIds={selection.selected}
                  onRowClick={onRowClick}
                  onBulkDelete={() => setConfirmBulkDelete(true)}
                  handlers={handlers}
                  creating={creatingIn === group.project.id}
                  onToggleCollapsed={() => updatePrefs(toggleCollapsed(prefs, group.project.id))}
                  onToggleFavorite={() => updatePrefs(toggleFavorite(prefs, group.project.id))}
                  onToggleSeeAll={() => toggleSeeAll(group.project.id)}
                  onNewSession={() => onNewInProject(group.project.id)}
                  onCopyPath={() => copyPath(group.project.path)}
                  stats={projectSessionStats(sessions, group.project.id)}
                  runningCount={badge?.running ?? 0}
                  unreadCount={badge?.unread ?? 0}
                  onRemove={() => onRemoveProject(group.project)}
                />
              );
            })}
            {model.archived.length > 0 && (
              <li className="mt-3">
                <SectionLabel icon={<Archive className="h-3.5 w-3.5" />}>Archived</SectionLabel>
                <ul className="space-y-px">
                  {model.archived.map(({ session, projectName }) => (
                    <SessionRow
                      key={session.id}
                      session={session}
                      active={session.id === activeId}
                      selected={selection.selected.has(session.id)}
                      selectedCount={selection.selected.size}
                      onRowClick={onRowClick}
                      onBulkDelete={() => setConfirmBulkDelete(true)}
                      handlers={handlers}
                      suffix={projectName}
                      dimmed
                    />
                  ))}
                </ul>
              </li>
            )}
            {!loading && !error && model.groups.length === 0 && model.pinned.length === 0 && (
              <li className="px-3 py-6 text-center text-sm text-muted">
                {filter === 'active' ? 'No active sessions' : filter === 'unread' ? 'No unread sessions' : 'No projects yet'}
              </li>
            )}
          </ul>
        )}
      </nav>

      {selectedSessions.length > 0 && (
        <div className="flex items-center justify-between gap-2 border-t border-border bg-raised/70 px-3 py-2 text-xs">
          <span className="font-medium text-fg">{selectedSessions.length} selected</span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setSelection((prev) => ({ ...prev, selected: new Set() }))}
              className="inline-flex h-7 items-center gap-1 rounded-md px-2 text-muted transition-colors hover:bg-raised hover:text-fg"
              title="Clear selection (Esc)"
            >
              <X className="h-3.5 w-3.5" /> Clear
            </button>
            <button
              type="button"
              onClick={() => setConfirmBulkDelete(true)}
              className="inline-flex h-7 items-center gap-1 rounded-md bg-danger/15 px-2.5 font-medium text-danger transition-colors hover:bg-danger/25"
            >
              <Trash2 className="h-3.5 w-3.5" /> Delete
            </button>
          </div>
        </div>
      )}
      {confirmBulkDelete && (
        <BulkDeleteSessionsDialog
          count={selectedSessions.length}
          onCancel={() => setConfirmBulkDelete(false)}
          onConfirm={confirmBulkRemove}
        />
      )}

      <div className="pb-safe flex items-center gap-1 border-t border-border px-2 py-1.5">
        <button type="button" onClick={onSwitchServer} className={clsx(navRowClass, 'flex-1')} title={version ? `Settings and servers · ${server.name} v${version}` : 'Settings and servers'}>
          <Settings className="h-4 w-4 shrink-0 text-muted" aria-hidden />
          <span className="shrink-0">Settings</span>
          {/* On desktop the server tabs show name and status; phones keep them here. */}
          <span className={clsx('ml-auto flex min-w-0 items-center gap-1.5 text-[11px] text-faint', serverTabs && 'lg:hidden')}>
            <span
              className={clsx(
                'h-1.5 w-1.5 shrink-0 rounded-full',
                connection === 'open' ? 'bg-success' : connection === 'connecting' ? 'bg-warn pulse-dot' : 'bg-danger',
              )}
              aria-label={`Connection ${connection}`}
              role="img"
            />
            <span className="truncate">
              {server.name}
              {version && ` · v${version}`} · {(auth && authStatusText(auth.state, auth.now)) ?? (connection === 'open' ? 'live' : connection)}
            </span>
          </span>
        </button>
        <SmallIconButton label="Refresh sessions" onClick={onRefresh}>
          <RefreshCw className="h-3.5 w-3.5" />
        </SmallIconButton>
      </div>
    </div>
  );
}

function SectionLabel({ children, icon }: { children: ReactNode; icon?: ReactNode }) {
  return (
    <div className="flex min-h-[28px] items-center gap-2 pl-2.5 text-[12px] text-faint">
      {icon}
      {children}
    </div>
  );
}

function SmallIconButton({
  label,
  onClick,
  children,
  expanded,
  buttonRef,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
  expanded?: boolean;
  buttonRef?: React.Ref<HTMLButtonElement>;
}) {
  return (
    <button
      ref={buttonRef}
      type="button"
      aria-label={label}
      title={label}
      aria-haspopup={expanded === undefined ? undefined : 'menu'}
      aria-expanded={expanded}
      onClick={onClick}
      className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg can-hover:h-[30px] can-hover:w-[30px]"
    >
      {children}
    </button>
  );
}
