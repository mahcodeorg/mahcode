// Pure session UI state and workspace rollup computation (§3.5).

import type { SessionRecord } from '../api/types';
import type { SessionUiState } from '../api/workspaces';
import { SESSION_UI_STATE_PRIORITY, UNREAD_ELIGIBLE_STATUSES } from '../api/workspaces';

export interface SessionStateFacts {
  status: SessionRecord['status'];
  attention?: SessionRecord['attention'];
  unread?: boolean;
  /** Whether the session has at least one turn (defaults to true when unknown). */
  hasTurns?: boolean;
}

/**
 * Derive the single UI state for a session from server facts (§3.5):
 * needs-you > working > failed > done-unread > done > idle.
 */
export function sessionUiState(facts: SessionStateFacts): SessionUiState {
  if (facts.attention != null) {
    return 'needs-you';
  }
  if (facts.status === 'running') {
    return 'working';
  }
  if (facts.status === 'faulted') {
    return 'failed';
  }
  if (facts.unread && UNREAD_ELIGIBLE_STATUSES.includes(facts.status)) {
    return 'done-unread';
  }
  if (facts.status === 'completed' || (facts.status === 'idle' && facts.hasTurns === true)) {
    return 'done';
  }
  return 'idle';
}

/**
 * Compute the highest-priority state across a workspace's sessions
 * (priority: needs-you > failed > working > done-unread > done > idle).
 */
export function rollupWorkspaceState(states: readonly SessionUiState[]): SessionUiState {
  if (states.length === 0) {
    return 'idle';
  }
  let bestIndex = SESSION_UI_STATE_PRIORITY.length - 1;
  for (const state of states) {
    const idx = SESSION_UI_STATE_PRIORITY.indexOf(state);
    if (idx !== -1 && idx < bestIndex) {
      bestIndex = idx;
    }
  }
  return SESSION_UI_STATE_PRIORITY[bestIndex] ?? 'idle';
}

/** Roll up directly from session records belonging to a workspace. */
export function rollupSessionsState(
  sessions: readonly SessionRecord[],
  hasTurnsById?: ReadonlyMap<string, boolean>,
): SessionUiState {
  const states = sessions.map((session) =>
    sessionUiState({
      status: session.status,
      attention: session.attention,
      unread: session.unread,
      hasTurns: hasTurnsById?.get(session.id),
    }),
  );
  return rollupWorkspaceState(states);
}
