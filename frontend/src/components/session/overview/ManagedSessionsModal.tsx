import { clsx } from 'clsx';
import { MessageSquare, Search, Square, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import type { SessionRecord } from '../../../api/types';

export const MANAGED_SESSIONS_PREVIEW_LIMIT = 5;

function sessionUpdatedTimestamp(session: SessionRecord): number {
  const raw = session.updated_at || session.created_at;
  if (!raw) return 0;
  const parsed = Date.parse(raw);
  return Number.isFinite(parsed) ? parsed : 0;
}

/**
 * Sort managed sessions with active (`running`) sessions first, then most
 * recently updated descending.
 */
export function sortManagedSessions(sessions: readonly SessionRecord[]): SessionRecord[] {
  return [...sessions].sort((a, b) => {
    const aRunning = a.status === 'running' ? 1 : 0;
    const bRunning = b.status === 'running' ? 1 : 0;
    if (aRunning !== bRunning) return bRunning - aRunning;
    return sessionUpdatedTimestamp(b) - sessionUpdatedTimestamp(a);
  });
}

/**
 * Filter sorted managed sessions by search query across title, agent, status,
 * and attention state.
 */
export function filterManagedSessions(
  sessions: readonly SessionRecord[],
  query: string,
): SessionRecord[] {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) return [...sessions];
  return sessions.filter((session) => {
    const fields = [session.title, session.agent, session.status, session.attention];
    return fields.some((value) => (value ? value.toLowerCase().includes(trimmed) : false));
  });
}

export function managedSessionLabel(session: SessionRecord): string {
  return session.title?.trim() || session.agent || 'Untitled session';
}

export function managedSessionDotClass(session: SessionRecord): string {
  if (session.attention) return 'bg-warn';
  if (session.status === 'running') return 'bg-accent pulse-dot';
  if (session.status === 'faulted') return 'bg-danger';
  return 'bg-success/80';
}

export interface ManagedSessionsModalProps {
  open: boolean;
  sessions: readonly SessionRecord[];
  botName?: string;
  onOpenSession?: (sessionId: string) => void;
  onStopSession?: (sessionId: string) => Promise<void> | void;
  onClose: () => void;
}

/**
 * Centered modal listing all managed sessions for a bot with search filtering,
 * status dots/labels, click-to-open, and stop button for running sessions.
 */
export function ManagedSessionsModal({
  open,
  sessions,
  botName,
  onOpenSession,
  onStopSession,
  onClose,
}: ManagedSessionsModalProps) {
  const [query, setQuery] = useState('');

  useEffect(() => {
    if (!open) return;
    setQuery('');
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  const sorted = useMemo(() => sortManagedSessions(sessions), [sessions]);
  const filtered = useMemo(() => filterManagedSessions(sorted, query), [sorted, query]);
  const runningCount = useMemo(
    () => sorted.filter((session) => session.status === 'running').length,
    [sorted],
  );

  if (!open || typeof document === 'undefined') return null;

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label={botName ? `${botName} managed sessions` : 'Managed sessions'}
      className="kb-dialog fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="kb-max flex max-h-[82vh] w-[min(92vw,560px)] flex-col rounded-xl border border-border bg-[rgb(var(--panel))] shadow-floating">
        <div className="flex items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
          <div className="flex min-w-0 items-center gap-2.5">
            <MessageSquare className="h-4 w-4 shrink-0 text-muted" aria-hidden />
            <div className="min-w-0">
              <h2 className="truncate text-[14px] font-semibold text-fg">Managed Sessions</h2>
              <p className="text-[11px] text-faint tabular-nums">
                {sorted.length} total
                {runningCount > 0 ? ` · ${runningCount} running` : ''}
                {query.trim() ? ` · ${filtered.length} matching` : ''}
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-fg/10 hover:text-fg focus-visible:bg-fg/10 focus-visible:outline-none"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>

        <div className="border-b border-border/50 px-4 py-2.5">
          <div className="relative">
            <Search
              className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
              aria-hidden
            />
            <input
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Filter sessions by title, agent, or status…"
              aria-label="Filter managed sessions"
              autoFocus
              className="w-full rounded-lg border border-input-border bg-surface py-1.5 pl-8 pr-2.5 text-[12px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none"
            />
          </div>
        </div>

        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <p className="py-6 text-center text-[12px] text-faint">
              {sorted.length === 0 ? 'No worker sessions yet.' : 'No sessions match your filter.'}
            </p>
          ) : (
            <ul className="space-y-0.5" aria-label="All managed sessions">
              {filtered.map((session) => {
                const running = session.status === 'running';
                const label = managedSessionLabel(session);
                return (
                  <li
                    key={session.id}
                    className="group flex items-center gap-2 rounded-lg px-2.5 py-1.5 transition-colors hover:bg-fg/[0.05]"
                  >
                    <span
                      className={clsx('h-2 w-2 shrink-0 rounded-full', managedSessionDotClass(session))}
                      aria-hidden
                    />
                    <button
                      type="button"
                      onClick={() => {
                        onOpenSession?.(session.id);
                        onClose();
                      }}
                      className="min-w-0 flex-1 text-left focus-visible:outline-none"
                    >
                      <span
                        className={clsx(
                          'block truncate text-[12px] font-medium',
                          running ? 'shimmer-text' : session.status === 'faulted' ? 'text-danger' : 'text-fg',
                        )}
                      >
                        {label}
                      </span>
                      {session.agent && session.title?.trim() ? (
                        <span className="block truncate text-[11px] text-faint">{session.agent}</span>
                      ) : null}
                    </button>
                    {session.attention ? (
                      <span className="shrink-0 rounded bg-warn/15 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                        {session.attention}
                      </span>
                    ) : (
                      <span className="shrink-0 text-[11px] text-faint">{session.status}</span>
                    )}
                    {running && onStopSession ? (
                      <button
                        type="button"
                        title="Stop session"
                        aria-label={`Stop ${label}`}
                        onClick={() => void onStopSession(session.id)}
                        className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger focus-visible:bg-danger/10 focus-visible:text-danger focus-visible:outline-none"
                      >
                        <Square className="h-3 w-3 fill-current" />
                      </button>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
