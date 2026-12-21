// Pure helpers for choosing which session a workspace click opens.

import type { SessionRecord } from '../api/types';

/** The workspace's most recently updated top-level, non-archived session. */
export function mostRecentSession(sessions: readonly SessionRecord[], workspaceId: string): SessionRecord | null {
  let best: SessionRecord | null = null;
  for (const s of sessions) {
    if (s.workspace_id !== workspaceId || s.parent_session_id || s.owner_session_id || s.archived_at) continue;
    if (!best || s.updated_at.localeCompare(best.updated_at) > 0) best = s;
  }
  return best;
}
