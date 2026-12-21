import type { SessionRecord } from '../../api/types';

/** Pinned sessions first; the rest keep their incoming (recency) order. */
export function pinnedFirst(sessions: readonly SessionRecord[]): SessionRecord[] {
  return [...sessions.filter((s) => s.pinned_at), ...sessions.filter((s) => !s.pinned_at)];
}
