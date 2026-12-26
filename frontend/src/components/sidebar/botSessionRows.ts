// Which of a bot's managed sessions the sidebar shows.

import type { SessionRecord } from '../../api/types';

export const MANAGED_SESSIONS_LIMIT = 5;

/** Running, compacting, failed (non-quota) or waiting on the user: shown even when folded. */
export function isLiveSession(
  session: SessionRecord,
  compactingSessionIds?: ReadonlySet<string>,
): boolean {
  const quotaFault = session.status === 'faulted' && session.quota_blocked != null;
  return (
    session.status === 'running' ||
    (session.status === 'faulted' && !quotaFault) ||
    session.attention != null ||
    Boolean(session.compacting) ||
    (compactingSessionIds?.has(session.id) ?? false)
  );
}

export interface BotSessionRowsOptions {
  expanded: boolean;
  showAll?: boolean;
  activeSessionId?: string | null;
  compactingSessionIds?: ReadonlySet<string>;
  /** Ids to keep on screen, in this order, while the user is pointing at them. */
  held?: readonly string[] | null;
}

/**
 * Folded: live sessions and the open one. Expanded: those plus idle ones up to
 * the limit, or everything with `showAll`. `sessions` must already be sorted.
 */
export function botSessionRows(
  sessions: readonly SessionRecord[],
  { expanded, showAll, activeSessionId, compactingSessionIds, held }: BotSessionRowsOptions,
) {
  const pinned = (s: SessionRecord) =>
    s.id === activeSessionId || isLiveSession(s, compactingSessionIds);
  const pinnedCount = sessions.filter(pinned).length;
  let room = Math.max(0, MANAGED_SESSIONS_LIMIT - pinnedCount);
  const limited = sessions.filter((s) => pinned(s) || (expanded && room-- > 0));
  const next = expanded && showAll ? [...sessions] : limited;

  let rows = next;
  if (held) {
    const byId = new Map(sessions.map((s) => [s.id, s]));
    const kept = held.flatMap((id) => byId.get(id) ?? []);
    rows = [...kept, ...next.filter((s) => !held.includes(s.id))];
  }

  const hiddenByLimit = sessions.length - limited.length;
  return { rows, hiddenByLimit, overLimit: hiddenByLimit > 0 };
}

/** `formatAgo` cut to fit a session row: `now`, `5m`, `13h`, `2d`, `3mo`, `1y`. */
export function shortAgo(ago: string): string {
  if (ago === 'just now') return 'now';
  return ago
    .replace(' ago', '')
    .replace(/ days?$/, 'd')
    .replace(/ months?$/, 'mo')
    .replace(/ years?$/, 'y');
}

/** True when folding would hide something, so the bot row needs its expand control. */
export function canFoldSessions(
  sessions: readonly SessionRecord[],
  activeSessionId?: string | null,
  compactingSessionIds?: ReadonlySet<string>,
): boolean {
  return sessions.some(
    (s) => s.id !== activeSessionId && !isLiveSession(s, compactingSessionIds),
  );
}
