// Pure eligibility check for combining multiple selected sidebar sessions.

import type { SessionRecord } from '../api/types';

export type CombineEligibilityResult =
  | { ok: true; projectId: string; sessionIds: string[] }
  | { ok: false; reason: string };

const LOCKING_ACTIVITIES = new Set(['combining', 'handoff', 'migrating', 'summarizing']);

/**
 * Validate whether `selectedIds` can be combined into one session.
 * - Requires >= 2 unique sessions present in `sessions`.
 * - All sessions must belong to the same `project_id` (any worktrees/workspaces allowed).
 * - None may be running, a persistent bot backing session, or already locked.
 */
export function checkCombineEligibility(
  selectedIds: readonly string[],
  sessions: readonly SessionRecord[],
  botSessionIds: ReadonlySet<string> = new Set(),
  lockedSessionIds: ReadonlySet<string> = new Set(),
): CombineEligibilityResult {
  const byId = new Map<string, SessionRecord>();
  for (const s of sessions) byId.set(s.id, s);

  const uniqueIds: string[] = [];
  const seen = new Set<string>();
  for (const id of selectedIds) {
    if (seen.has(id)) continue;
    seen.add(id);
    uniqueIds.push(id);
  }

  if (uniqueIds.length < 2) {
    return { ok: false, reason: 'Select at least 2 sessions to combine' };
  }

  const resolved: SessionRecord[] = [];
  for (const id of uniqueIds) {
    const rec = byId.get(id);
    if (!rec) {
      return { ok: false, reason: 'One or more selected sessions could not be found' };
    }
    resolved.push(rec);
  }

  const projectId = resolved[0]!.project_id;
  if (resolved.some((r) => r.project_id !== projectId)) {
    return { ok: false, reason: 'Selected sessions must belong to the same project' };
  }

  for (const rec of resolved) {
    if (botSessionIds.has(rec.id)) {
      return { ok: false, reason: 'Bot backing sessions cannot be combined' };
    }
    if (rec.status === 'running') {
      return { ok: false, reason: 'Wait for running sessions to finish before combining' };
    }
    if (
      lockedSessionIds.has(rec.id) ||
      rec.combining != null ||
      rec.handoff != null ||
      rec.migration != null ||
      (rec.activity != null && LOCKING_ACTIVITIES.has(rec.activity))
    ) {
      return { ok: false, reason: 'One or more selected sessions are currently locked' };
    }
  }

  return { ok: true, projectId, sessionIds: uniqueIds };
}
