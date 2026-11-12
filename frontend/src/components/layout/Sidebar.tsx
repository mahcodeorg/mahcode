import { clsx } from 'clsx';
import { Archive, ArrowLeftRight, FolderPlus, ListFilter, PanelLeftClose, Pin, Plus, RefreshCw, Search } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { ConnectionState } from '../../api/ws';
import { copyText } from '../../lib/clipboard';
import { buildSidebarModel } from '../../session/sidebarModel';
import type { AuthView } from '../../session/useAuthState';
import { authStatusText } from '../servers/AuthNotice';
import { browserStore, type ServerConfig } from '../../store/servers';
import { loadSidebarPrefs, saveSidebarPrefs, toggleCollapsed, type SidebarPrefs } from '../../store/sidebarPrefs';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from '../ui/Menu';
import { Button, IconButton, Spinner } from '../ui/primitives';
import { toast } from '../ui/Toast';
import { ProjectGroup } from './sidebar/ProjectGroup';
import type { RowHandlers } from './sidebar/rowHandlers';
import { SessionRow } from './sidebar/SessionRow';

export function Sidebar({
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
  onRefresh,
  onSwitchServer,
  onCollapse,
}: {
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
  onRefresh: () => void;
  onSwitchServer: () => void;
  onCollapse: () => void;
}) {
  const store = useMemo(() => browserStore(), []);
  const [query, setQuery] = useState('');
  const [prefs, setPrefs] = useState<SidebarPrefs>(() => loadSidebarPrefs(store, server.id));
  const [seeAll, setSeeAll] = useState<ReadonlySet<string>>(() => new Set());
  const [sortOpen, setSortOpen] = useState(false);
  const sortRef = useRef<HTMLButtonElement>(null);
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

  const model = useMemo(
    () => buildSidebarModel({ sessions, projects, query, sort: prefs.sort, showArchived: prefs.showArchived, seeAll }),
    [sessions, projects, query, prefs.sort, prefs.showArchived, seeAll],
  );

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
      <div className="flex items-center gap-1 px-2 pt-2">
        <Button variant="primary" className="flex-1" onClick={onNew}>
          <Plus className="h-4 w-4" /> New session
        </Button>
        <IconButton label="Hide sidebar" onClick={onCollapse}>
          <PanelLeftClose className="h-5 w-5" />
        </IconButton>
      </div>

      <div className="px-3 pb-2 pt-3">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
          <input
            className="min-h-[40px] w-full rounded-lg border border-border bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:border-accent focus:outline-none sm:text-sm"
            placeholder="Search sessions"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            type="search"
            aria-label="Search sessions"
          />
        </div>
      </div>

      <nav className="scroll-thin min-h-0 flex-1 overflow-y-auto px-2 pb-3" aria-label="Sessions">
        {model.kind === 'tree' && (
          <div className="flex items-center justify-between py-1 pl-2 pr-1">
            <h2 className="text-xs font-medium text-faint">Projects</h2>
            <div className="flex items-center">
              <SmallIconButton label="Sort and filter" onClick={() => setSortOpen((open) => !open)} buttonRef={sortRef} expanded={sortOpen}>
                <ListFilter className="h-4 w-4" />
              </SmallIconButton>
              <SmallIconButton label="New project" onClick={onNewProject}>
                <FolderPlus className="h-4 w-4" />
              </SmallIconButton>
            </div>
          </div>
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
                    <SessionRow key={session.id} session={session} active={session.id === activeId} handlers={handlers} suffix={projectName} />
                  ))}
                </ul>
              </li>
            )}
            {model.groups.map((group) => (
              <ProjectGroup
                key={group.project.id}
                group={group}
                collapsed={prefs.collapsed.includes(group.project.id)}
                activeId={activeId}
                handlers={handlers}
                creating={creatingIn === group.project.id}
                onToggleCollapsed={() => updatePrefs(toggleCollapsed(prefs, group.project.id))}
                onToggleSeeAll={() => toggleSeeAll(group.project.id)}
                onNewSession={() => onNewInProject(group.project.id)}
                onCopyPath={() => copyPath(group.project.path)}
              />
            ))}
            {model.archived.length > 0 && (
              <li className="mt-3">
                <SectionLabel icon={<Archive className="h-3.5 w-3.5" />}>Archived</SectionLabel>
                <ul className="space-y-px">
                  {model.archived.map(({ session, projectName }) => (
                    <SessionRow key={session.id} session={session} active={session.id === activeId} handlers={handlers} suffix={projectName} dimmed />
                  ))}
                </ul>
              </li>
            )}
            {!loading && !error && model.groups.length === 0 && model.pinned.length === 0 && (
              <li className="px-3 py-6 text-center text-sm text-muted">No projects yet</li>
            )}
          </ul>
        )}
      </nav>

      <div className="pb-safe flex items-center gap-1 border-t border-border px-2 py-2">
        <button
          type="button"
          onClick={onSwitchServer}
          className="flex min-h-[44px] min-w-0 flex-1 items-center gap-2 rounded-lg px-2 text-left hover:bg-raised"
          title="Switch server"
        >
          <span
            className={clsx(
              'h-2 w-2 shrink-0 rounded-full',
              connection === 'open' ? 'bg-success' : connection === 'connecting' ? 'bg-warn pulse-dot' : 'bg-danger',
            )}
            aria-label={`Connection ${connection}`}
            role="img"
          />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{server.name}</span>
            <span className="block truncate text-xs text-muted">
              v{version} · {(auth && authStatusText(auth.state, auth.now)) ?? (connection === 'open' ? 'live' : connection)}
            </span>
          </span>
          <ArrowLeftRight className="h-4 w-4 shrink-0 text-muted" />
        </button>
        <IconButton label="Refresh sessions" onClick={onRefresh}>
          <RefreshCw className="h-4 w-4" />
        </IconButton>
      </div>
    </div>
  );
}

function SectionLabel({ children, icon }: { children: ReactNode; icon?: ReactNode }) {
  return (
    <div className="flex min-h-[32px] items-center gap-2 pl-2 text-xs font-medium text-faint">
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
      className="inline-flex h-10 w-10 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg can-hover:h-7 can-hover:w-7"
    >
      {children}
    </button>
  );
}
