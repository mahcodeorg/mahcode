import { clsx } from 'clsx';
import { useState } from 'react';
import type { SessionRecord } from '../../api/types';
import { sessionUiState } from '../../workspace/status';
import { managedSessionLabel } from '../session/overview/ManagedSessionsModal';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { botSessionRows, shortAgo } from './botSessionRows';
import { formatAgo } from './SessionMiniRow';

export interface BotSessionListProps {
  id: string;
  botId: string;
  botName: string;
  /** All of the bot's sessions, already sorted. */
  sessions: readonly SessionRecord[];
  expanded: boolean;
  activeSessionId: string | null;
  compactingSessionIds?: ReadonlySet<string>;
  onSelect?: (session: SessionRecord) => void;
  nowMs?: number;
}

/** A bot's worker sessions, indented to the bot row's text column. */
export function BotSessionList({
  id,
  botId,
  botName,
  sessions,
  expanded,
  activeSessionId,
  compactingSessionIds,
  onSelect,
  nowMs,
}: BotSessionListProps) {
  const [showAll, setShowAll] = useState(false);
  // Rows on screen when the pointer or focus came in. They stay put until it
  // leaves, so a session that finishes does not vanish from under a click.
  const [held, setHeld] = useState<readonly string[] | null>(null);
  const { rows, hiddenByLimit, overLimit } = botSessionRows(sessions, {
    expanded,
    showAll,
    activeSessionId,
    compactingSessionIds,
    held,
  });
  if (rows.length === 0) return null;

  const hold = () => setHeld((prev) => prev ?? rows.map((s) => s.id));

  return (
    <ul
      id={id}
      aria-label={`${botName} managed sessions`}
      data-testid="bot-managed-sessions"
      data-managed-for={botId}
      className="pb-1"
      onMouseEnter={hold}
      onMouseLeave={() => setHeld(null)}
      onFocus={hold}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setHeld(null);
      }}
    >
      {rows.map((session) => {
        const compacting =
          Boolean(session.compacting) || (compactingSessionIds?.has(session.id) ?? false);
        const state = sessionUiState({
          status: compacting ? 'running' : session.status,
          attention: session.attention,
        });
        const quotaBlocked = session.quota_blocked != null;
        const quotaAmber = quotaBlocked && state !== 'working' && state !== 'needs-you';
        const selected = session.id === activeSessionId;
        const label = managedSessionLabel(session);
        const lastAt = session.last_message_at ?? session.updated_at;
        const ago = shortAgo(formatAgo(lastAt, nowMs));
        return (
          <li key={session.id}>
            <button
              type="button"
              data-testid="bot-managed-session-row"
              data-session-id={session.id}
              data-state={quotaAmber ? 'quota-blocked' : state}
              aria-current={selected ? 'true' : undefined}
              title={quotaAmber ? `${label} (Quota limit)` : label}
              onClick={() => onSelect?.(session)}
              className={clsx(
                // pl-[54px] + 12px mark + 4px gap = the bot row's text column.
                'relative flex h-6 w-full items-center gap-1 rounded-md pl-[54px] pr-2 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60 touch:h-10',
                selected ? 'session-card-selected' : 'hover:bg-fg/[0.06]',
              )}
            >
              <span className="flex w-3 shrink-0 justify-center">
                {quotaAmber ? (
                  <span
                    className="inline-flex h-2.5 w-2.5 shrink-0 items-center justify-center"
                    role="img"
                    aria-label="Quota limit"
                    title="Quota limit"
                  >
                    <span className="inline-block h-1.5 w-1.5 rounded-full bg-warn" />
                  </span>
                ) : (
                  <AgentStatusMark state={state === 'done' ? 'idle' : state} size={10} />
                )}
              </span>
              <span
                className={clsx(
                  'min-w-0 flex-1 truncate text-[12px]',
                  state === 'working'
                    ? 'shimmer-text font-medium'
                    : quotaAmber
                      ? 'text-warn'
                      : state === 'failed'
                        ? 'text-danger'
                        : selected || state === 'needs-you'
                          ? 'font-medium text-fg'
                          : 'text-muted',
                )}
              >
                {label}
              </span>
              {session.attention ? (
                <span className="shrink-0 rounded bg-warn/15 px-1 text-[10px] font-medium leading-[15px] text-working-ink">
                  {session.attention}
                </span>
              ) : ago ? (
                <span
                  className="shrink-0 text-[11px] tabular-nums text-faint"
                  title={`Last activity: ${new Date(lastAt).toLocaleString()}`}
                >
                  {ago}
                </span>
              ) : null}
            </button>
          </li>
        );
      })}
      {expanded && overLimit ? (
        <li>
          <button
            type="button"
            data-testid="bot-managed-sessions-more"
            aria-expanded={showAll}
            onClick={() => {
              setHeld(null);
              setShowAll((v) => !v);
            }}
            className="flex h-6 w-full items-center rounded-md pl-[70px] pr-2 text-left text-[11px] text-faint outline-none transition-colors hover:bg-fg/[0.06] hover:text-fg focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60 touch:h-10"
          >
            {showAll ? 'Show less' : `Show more (+${hiddenByLimit})`}
          </button>
        </li>
      ) : null}
    </ul>
  );
}
