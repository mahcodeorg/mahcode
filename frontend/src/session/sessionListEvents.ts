// Applies the daemon's global session-meta WebSocket events to the cached
// session list. Pure so it can be unit tested without a socket.

import type { SessionRecord, SystemEvent } from '../api/types';
import { UNREAD_ELIGIBLE_STATUSES } from '../api/workspaces';
import { contextTokensOf } from './contextTokens';

export interface SessionListUpdate {
  sessions: SessionRecord[];
  /** The event referenced a session we do not know: re-fetch the list. */
  refresh: boolean;
}

/** Ids of `rootId` and every session descending from it. */
export function sessionTreeIds(sessions: readonly SessionRecord[], rootId: string): Set<string> {
  const ids = new Set([rootId]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const s of sessions) {
      if (s.parent_session_id && ids.has(s.parent_session_id) && !ids.has(s.id)) {
        ids.add(s.id);
        grew = true;
      }
    }
  }
  return ids;
}

/** Events the session list reacts to (shared by the single-host and multi-host stores). */
export const LIST_EVENTS = new Set<string>([
  'session_created',
  'session_renamed',
  'session_status_changed',
  'session_metadata_changed',
  'session_model_changed',
  'session_deleted',
  'session_migration_started',
  'session_migration_finished',
  'session_handoff_started',
  'session_handoff_finished',
  'session_combine_updated',
  'session_combine_removed',
  // Keep the card's last-message time and context gauge roughly current.
  'user_message_added',
  'turn_completed',
  'step_progress',
  'compaction_started',
  'compaction_completed',
]);

/** A list fetched mid-compaction still carries its flags; drop them when it ends. */
function compactionOver(sessions: SessionRecord[], id: string): Partial<SessionRecord> {
  const session = sessions.find((s) => s.id === id);
  if (!session?.compacting && session?.activity !== 'compacting' && session?.activity !== 'summarizing') {
    return {};
  }
  return {
    compacting: false,
    ...(session.activity === 'compacting' || session.activity === 'summarizing' ? { activity: null } : {}),
  };
}

export function applySessionListEvent(sessions: SessionRecord[], event: SystemEvent, nowIso: string): SessionListUpdate {
  const unchanged = { sessions, refresh: false };
  const patch = (id: string, fields: Partial<SessionRecord>): SessionListUpdate => {
    if (!sessions.some((s) => s.id === id)) return { sessions, refresh: true };
    return { sessions: sessions.map((s) => (s.id === id ? { ...s, ...fields } : s)), refresh: false };
  };
  switch (event.type) {
    case 'session_created':
      return { sessions, refresh: true };
    case 'session_renamed':
      return patch(event.session_id, { title: event.title });
    case 'session_status_changed': {
      // Mirrors the server: every terminal status write advances
      // status_changed_at, so the session is unread again even if it already
      // was in that status — except when finishing compaction or summarization.
      const finished = UNREAD_ELIGIBLE_STATUSES.includes(event.status);
      const existing = sessions.find((s) => s.id === event.session_id);
      const isCompacting = Boolean(
        existing?.compacting || existing?.activity === 'compacting' || existing?.activity === 'summarizing',
      );
      if (isCompacting && finished) {
        return patch(event.session_id, {
          ...compactionOver(sessions, event.session_id),
          status: event.status,
          updated_at: nowIso,
        });
      }
      return patch(event.session_id, {
        // A failed compaction ends with a status, not `compaction_completed`.
        ...(event.status === 'running' ? {} : compactionOver(sessions, event.session_id)),
        status: event.status,
        updated_at: nowIso,
        status_changed_at: nowIso,
        unread: finished,
        ...(finished ? { marked_unread: false } : {}),
      });
    }
    case 'session_metadata_changed':
      return patch(event.session_id, { pinned_at: event.pinned_at, archived_at: event.archived_at });
    case 'session_model_changed':
      return patch(event.session_id, { selected_model: event.selected_model });
    case 'session_migration_started':
      return patch(event.session_id, {
        activity: event.strategy === 'summarize' ? 'summarizing' : 'migrating',
      });
    case 'session_migration_finished':
      return patch(event.session_id, { activity: null });
    case 'session_handoff_started':
      return patch(event.session_id, { activity: 'handoff' });
    case 'session_handoff_finished':
      return patch(event.session_id, { activity: null });
    case 'session_combine_updated': {
      const idSet = new Set(event.session_ids);
      const isDone = event.status === 'done';
      const nextSessions = sessions.map((s) =>
        idSet.has(s.id) ? { ...s, activity: isDone ? null : ('combining' as const) } : s,
      );
      return {
        sessions: nextSessions,
        refresh: isDone && Boolean(event.target_session_id),
      };
    }
    case 'session_combine_removed': {
      const idSet = new Set(event.session_ids);
      return {
        sessions: sessions.map((s) =>
          idSet.has(s.id) ? { ...s, activity: null, combining: null } : s,
        ),
        refresh: false,
      };
    }
    case 'user_message_added':
    case 'turn_completed': {
      // Cosmetic stats: never trigger a refetch for an unknown session.
      if (!sessions.some((s) => s.id === event.session_id)) return unchanged;
      return patch(event.session_id, { last_message_at: nowIso });
    }
    case 'step_progress': {
      if (!sessions.some((s) => s.id === event.session_id)) return unchanged;
      const context = contextTokensOf(event.token_usage);
      const window = event.token_usage.context_window;
      return patch(event.session_id, {
        ...(context > 0 ? { context_tokens: context } : {}),
        ...(typeof window === 'number' && window > 0 ? { context_window: window } : {}),
        last_message_at: nowIso,
      });
    }
    case 'compaction_started':
      if (!sessions.some((s) => s.id === event.session_id)) return unchanged;
      return patch(event.session_id, { compacting: true });
    case 'compaction_completed': {
      if (!sessions.some((s) => s.id === event.session_id)) return unchanged;
      return patch(event.session_id, {
        ...compactionOver(sessions, event.session_id),
        context_tokens: event.tokens_after > 0 ? event.tokens_after : null,
      });
    }
    case 'session_deleted': {
      if (!sessions.some((s) => s.id === event.session_id)) return unchanged;
      const doomed = sessionTreeIds(sessions, event.session_id);
      return { sessions: sessions.filter((s) => !doomed.has(s.id)), refresh: false };
    }
    default:
      return unchanged;
  }
}
