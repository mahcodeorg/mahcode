import { clsx } from 'clsx';
import { useState } from 'react';
import type { SessionRecord } from '../../api/types';

export interface WaitingOnSessionsBannerProps {
  /** Running managed sessions owned by the current session. */
  sessions: readonly SessionRecord[];
  /** Optional handler to open or focus a running managed session. */
  onOpenSession?: (sessionId: string) => void;
}

/**
 * Filter a session list to active (non-archived, running) managed sessions
 * owned by `ownerSessionId`.
 */
export function runningManagedSessions(
  allSessions: readonly SessionRecord[] | undefined,
  ownerSessionId: string,
): SessionRecord[] {
  if (!allSessions || allSessions.length === 0) return [];
  return allSessions.filter(
    (s) => !s.archived_at && s.owner_session_id === ownerSessionId && s.status === 'running',
  );
}

/**
 * Subtle, crisp status pill rendered above the composer when the parent
 * session itself is idle while 1+ managed worker sessions are still running.
 */
export function WaitingOnSessionsBanner({
  sessions,
  onOpenSession,
}: WaitingOnSessionsBannerProps) {
  const [expanded, setExpanded] = useState(false);

  if (sessions.length === 0) return null;

  const count = sessions.length;
  const label =
    count === 1
      ? 'Waiting on 1 managed session…'
      : `Waiting on ${count} managed sessions…`;

  const inlineLimit = 2;
  const showInline = !expanded && sessions.length <= inlineLimit;
  const visibleSessions = expanded ? sessions : showInline ? sessions : [];

  return (
    <div
      role="status"
      aria-live="polite"
      data-testid="waiting-on-sessions-banner"
      data-running-count={count}
      className="waiting-banner mx-auto flex w-full max-w-3xl items-center gap-2 px-3 pb-1 pt-1.5 sm:px-4"
    >
      <div className="relative z-10 flex min-w-0 flex-1 flex-wrap items-center gap-2 rounded-lg border border-accent/25 bg-accent/[0.06] px-2.5 py-1.5 text-[12px] leading-4 text-fg">
        <span
          aria-hidden
          className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent pulse-dot"
        />
        {sessions.length > inlineLimit ? (
          <button
            type="button"
            aria-expanded={expanded}
            onClick={() => setExpanded((v) => !v)}
            className="min-w-0 shrink-0 text-left font-medium text-fg hover:text-accent focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent"
          >
            {label}
          </button>
        ) : (
          <span className="shimmer-text min-w-0 shrink-0 font-medium">{label}</span>
        )}
        {visibleSessions.length > 0 ? (
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {visibleSessions.map((session) => {
              const title = session.title?.trim() || session.agent || 'Untitled session';
              return onOpenSession ? (
                <button
                  key={session.id}
                  type="button"
                  onClick={() => onOpenSession(session.id)}
                  className={clsx(
                    'max-w-[180px] truncate rounded-md border border-border/70 bg-[rgb(var(--panel))] px-2 py-0.5 text-[11px] font-medium text-muted transition-colors hover:border-accent/50 hover:text-fg focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent',
                  )}
                  title={title}
                >
                  {title}
                </button>
              ) : (
                <span
                  key={session.id}
                  className="max-w-[180px] truncate rounded-md border border-border/70 bg-[rgb(var(--panel))] px-2 py-0.5 text-[11px] font-medium text-muted"
                  title={title}
                >
                  {title}
                </span>
              );
            })}
          </div>
        ) : null}
        {sessions.length > inlineLimit ? (
          <button
            type="button"
            aria-expanded={expanded}
            onClick={() => setExpanded((v) => !v)}
            className="ml-auto shrink-0 text-[11px] font-medium text-muted hover:text-fg"
          >
            {expanded ? 'Hide' : 'Show'}
          </button>
        ) : null}
      </div>
    </div>
  );
}
