// Reconcile subagent children after a (re)connect: status events missed while
// the socket was down (phones drop it when backgrounded) would otherwise leave
// links/cards spinning forever. We re-read each still-running child's real
// status and replay it as a `session_status_changed` event so the reducer
// updates links and cards through the same path as live events.

import type { ServerMessage, SessionRecord, SessionStatus } from '../api/types';
import type { SessionViewState } from './state';

export const RECONCILE_CONCURRENCY = 8;

/** Child session ids whose link or tool card is still marked running. */
export function childrenToReconcile(state: SessionViewState): string[] {
  const ids = new Set<string>();
  for (const link of Object.values(state.subagents)) if (link.status === 'running') ids.add(link.sessionId);
  for (const item of state.items) {
    if (item.kind !== 'assistant') continue;
    for (const tool of item.tools) if (tool.child?.status === 'running') ids.add(tool.child.sessionId);
  }
  return [...ids];
}

/** Outcome of reading one child: its record, `null` when deleted (404), or `undefined` on a transient error. */
export type ChildLookup = SessionRecord | null | undefined;

/** Status events to dispatch for fetched children (transient errors are skipped). */
export function reconcileEvents(results: Array<[string, ChildLookup]>): ServerMessage[] {
  const events: ServerMessage[] = [];
  for (const [id, record] of results) {
    if (record === undefined) continue;
    const status: SessionStatus = record === null ? 'completed' : record.status;
    if (status === 'running') continue;
    events.push({ kind: 'event', type: 'session_status_changed', session_id: id, status });
  }
  return events;
}

/** Runs `fetch` over `ids` with bounded concurrency. */
export async function lookupChildren(
  ids: string[],
  fetch: (id: string) => Promise<SessionRecord>,
  limit = RECONCILE_CONCURRENCY,
): Promise<Array<[string, ChildLookup]>> {
  const results: Array<[string, ChildLookup]> = [];
  let next = 0;
  const worker = async () => {
    while (next < ids.length) {
      const id = ids[next++]!;
      try {
        results.push([id, await fetch(id)]);
      } catch (error) {
        results.push([id, isNotFound(error) ? null : undefined]);
      }
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, ids.length) }, worker));
  return results;
}

function isNotFound(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false;
  const e = error as { status?: unknown; message?: unknown };
  if (e.status === 404) return true;
  return typeof e.message === 'string' && /\b404\b|not found/i.test(e.message);
}
