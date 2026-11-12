// Per-server "last seen" tracking for the sidebar's unread dots.
//
// A session is unread when its `updated_at` is newer than the last time the
// user opened it. Sessions never opened compare against `baseline`, the
// moment tracking started for this server, so a first visit does not flag
// the entire history as unread. "Mark as unread" stores the epoch.

import type { SessionRecord } from '../api/types';
import type { KeyValueStore } from './servers';

const PREFIX = 'mahcode.lastSeen.v1.';
const EPOCH = '1970-01-01T00:00:00.000Z';

export interface UnreadState {
  baseline: string;
  seen: Record<string, string>;
}

const ms = (iso: string | null | undefined): number => {
  const value = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(value) ? 0 : value;
};

export function loadUnread(store: KeyValueStore | null, serverId: string, nowIso: string): UnreadState {
  const fresh: UnreadState = { baseline: nowIso, seen: {} };
  if (!store) return fresh;
  try {
    const raw = store.getItem(PREFIX + serverId);
    if (!raw) {
      saveUnread(store, serverId, fresh);
      return fresh;
    }
    const parsed = JSON.parse(raw) as Partial<UnreadState>;
    const seen: Record<string, string> = {};
    if (parsed.seen && typeof parsed.seen === 'object') {
      for (const [id, value] of Object.entries(parsed.seen)) if (typeof value === 'string') seen[id] = value;
    }
    return { baseline: typeof parsed.baseline === 'string' ? parsed.baseline : nowIso, seen };
  } catch {
    return fresh;
  }
}

export function saveUnread(store: KeyValueStore | null, serverId: string, state: UnreadState): void {
  try {
    store?.setItem(PREFIX + serverId, JSON.stringify(state));
  } catch {
    /* storage unavailable: unread state is per-tab only */
  }
}

export function isUnread(state: UnreadState, session: Pick<SessionRecord, 'id' | 'updated_at'>): boolean {
  const seen = state.seen[session.id] ?? state.baseline;
  return ms(session.updated_at) > ms(seen);
}

/** Record `session` as seen at its current `updated_at`. Returns `state` when unchanged. */
export function markSeen(state: UnreadState, session: Pick<SessionRecord, 'id' | 'updated_at'>): UnreadState {
  if (state.seen[session.id] === session.updated_at) return state;
  return { ...state, seen: { ...state.seen, [session.id]: session.updated_at } };
}

export function markUnseen(state: UnreadState, sessionId: string): UnreadState {
  return { ...state, seen: { ...state.seen, [sessionId]: EPOCH } };
}

/** Drop entries for sessions that no longer exist. */
export function pruneUnread(state: UnreadState, liveIds: ReadonlySet<string>): UnreadState {
  const entries = Object.entries(state.seen);
  const kept = entries.filter(([id]) => liveIds.has(id));
  if (kept.length === entries.length) return state;
  return { ...state, seen: Object.fromEntries(kept) };
}
