import { clsx } from 'clsx';
import { ArrowLeftRight, PanelLeftClose, Plus, RefreshCw, Search } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { ConnectionState } from '../../api/ws';
import { relativeTime } from '../../lib/format';
import type { ServerConfig } from '../../store/servers';
import { Button, IconButton, Spinner, StatusDot } from '../ui/primitives';

const ALL = '__all__';

export function Sidebar({
  server,
  version,
  connection,
  projects,
  sessions,
  loading,
  error,
  activeId,
  onSelect,
  onNew,
  onRefresh,
  onSwitchServer,
  onCollapse,
}: {
  server: ServerConfig;
  version: string;
  connection: ConnectionState;
  projects: ProjectRecord[];
  sessions: SessionRecord[];
  loading: boolean;
  error: string | null;
  activeId: string | null;
  onSelect: (id: string) => void;
  onNew: () => void;
  onRefresh: () => void;
  onSwitchServer: () => void;
  onCollapse: () => void;
}) {
  const [query, setQuery] = useState('');
  const [projectFilter, setProjectFilter] = useState(ALL);
  const [, setTick] = useState(0);

  // Re-render periodically so relative times stay current.
  useEffect(() => {
    const timer = setInterval(() => setTick((t) => t + 1), 30_000);
    return () => clearInterval(timer);
  }, []);

  const projectNames = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);

  const visible = useMemo(() => {
    const term = query.trim().toLowerCase();
    return sessions
      .filter((s) => !s.parent_session_id)
      .filter((s) => projectFilter === ALL || s.project_id === projectFilter)
      .filter((s) => !term || (s.title ?? '').toLowerCase().includes(term) || (projectNames.get(s.project_id) ?? '').toLowerCase().includes(term))
      .sort((a, b) => Date.parse(b.updated_at) - Date.parse(a.updated_at));
  }, [sessions, query, projectFilter, projectNames]);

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

      <div className="space-y-2 px-3 py-3">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
          <input
            className="min-h-[40px] w-full rounded-lg border border-border bg-bg pl-9 pr-3 text-[16px] placeholder:text-faint focus:border-accent focus:outline-none sm:text-sm"
            placeholder="Search sessions"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            type="search"
          />
        </div>
        {projects.length > 1 && (
          <select
            className="min-h-[40px] w-full rounded-lg border border-border bg-bg px-2 text-[16px] text-fg focus:border-accent focus:outline-none sm:text-sm"
            value={projectFilter}
            onChange={(e) => setProjectFilter(e.target.value)}
            aria-label="Filter by project"
          >
            <option value={ALL}>All projects</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        )}
      </div>

      <nav className="scroll-thin min-h-0 flex-1 overflow-y-auto px-2 pb-2" aria-label="Sessions">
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
        {!loading && !error && visible.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted">No sessions</p>}
        <ul className="space-y-0.5">
          {visible.map((s) => (
            <li key={s.id}>
              <button
                type="button"
                onClick={() => onSelect(s.id)}
                className={clsx(
                  'flex min-h-[52px] w-full flex-col justify-center rounded-lg px-3 py-1.5 text-left transition-colors',
                  s.id === activeId ? 'bg-raised' : 'hover:bg-raised/60',
                )}
                aria-current={s.id === activeId ? 'page' : undefined}
              >
                <span className="flex w-full items-center gap-2">
                  <span className="min-w-0 flex-1 truncate text-sm font-medium">{s.title || 'Untitled session'}</span>
                  {s.status === 'running' && <StatusDot status="running" />}
                  {s.status === 'faulted' && <StatusDot status="faulted" />}
                </span>
                <span className="flex w-full gap-1.5 truncate text-xs text-muted">
                  <span className="truncate">{projectNames.get(s.project_id) ?? 'project'}</span>
                  <span aria-hidden>·</span>
                  <span className="shrink-0">{relativeTime(s.updated_at)}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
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
              v{version} · {connection === 'open' ? 'live' : connection}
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
