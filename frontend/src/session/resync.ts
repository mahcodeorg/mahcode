// Merging a freshly fetched latest history page into an already loaded
// transcript (reconnect, app resume, history-changed): older pages the user
// scrolled back to, row keys and local-only rows survive the re-fetch.

import { LAST_ERROR_KEY } from './hydrate';
import type { MessageRecord } from '../api/types';
import { isCompactionMarker } from './hydrate';
import type { SessionViewState, TranscriptItem } from './state';

/** Persisted message id behind a row; null for rows that exist only locally. */
function recordId(item: TranscriptItem): string | null {
  if (item.kind === 'assistant') return item.messageId;
  if (item.kind === 'user') return item.delivery || item.held ? null : item.key;
  return item.key.startsWith('notice-') ? null : item.key.replace(/-c$/, '');
}

/** False when the page leaves a gap after the newest rows already shown. */
export function reachesLoaded(items: TranscriptItem[], messages: MessageRecord[]): boolean {
  const ids = new Set(messages.map((m) => m.id));
  let persisted = false;
  for (const item of items) {
    const id = recordId(item);
    if (id === null) continue;
    if (ids.has(id)) return true;
    persisted = true;
  }
  return !persisted;
}

/** True when the page holds a compaction row written after what was on screen. */
function compactionFinished(previous: SessionViewState, messages: MessageRecord[]): boolean {
  let newestShown = -1;
  for (const item of previous.items) {
    const id = recordId(item);
    if (id !== null) newestShown = Math.max(newestShown, messages.findIndex((m) => m.id === id));
  }
  return messages.some((m, i) => i > newestShown && isCompactionMarker(m) && m.id !== previous.compactionMarker);
}

/**
 * State that only live events carry, which a re-fetch must not reset. Events
 * buffered during the fetch are replayed on top and still end or extend it.
 */
function liveState(
  previous: SessionViewState,
  next: SessionViewState,
  messages: MessageRecord[],
  now: number,
): Partial<SessionViewState> {
  const finished = compactionFinished(previous, messages);
  const sameRun = previous.compacting && !finished;
  // The fetched record says so, or this view saw it start and history shows no end.
  const compacting = next.compacting || (sameRun && next.running);
  // A fetched snapshot knows the real start and stage; prefer it to our own.
  const snapshot = next.summaryProgress;
  const compactingSince = compacting
    ? ((!snapshot && sameRun ? previous.compactingSince : null) ?? next.compactingSince)
    : null;
  const sameHandoff =
    previous.handoff && next.handoff && previous.handoff.model === next.handoff.model &&
    previous.handoff.override_current === next.handoff.override_current;
  const sameMigration =
    previous.migration && next.migration && previous.migration.from_key === next.migration.from_key &&
    previous.migration.to_key === next.migration.to_key;
  // Totals only grow; the fetched page sums just its own steps.
  const usage = { ...next.usage };
  const counters = ['input_tokens', 'output_tokens', 'reasoning_tokens', 'cache_read_tokens', 'cache_write_tokens'] as const;
  for (const key of counters) {
    usage[key] = Math.max(usage[key], previous.usage[key]);
  }
  // A page without any reported usage says nothing about the context gauge.
  const gauge =
    next.lastInputTokens === null
      ? { lastInputTokens: previous.lastInputTokens, lastContextWindow: previous.lastContextWindow }
      : {};
  const retry = previous.retry;
  return {
    ...gauge,
    usage,
    compacting,
    compactingSince,
    phase: compacting ? { kind: 'compacting', since: compactingSince ?? now } : next.phase,
    handoffSince: sameHandoff && !snapshot ? previous.handoffSince : next.handoffSince,
    migrationSince: sameMigration && !snapshot ? previous.migrationSince : next.migrationSince,
    summaryProgress: snapshot ?? (compacting || sameHandoff || sameMigration ? previous.summaryProgress : null),
    retry: next.running && retry && now < retry.at + retry.retryInSeconds * 1000 ? retry : null,
  };
}

export function mergeResync(
  previous: SessionViewState,
  next: SessionViewState,
  messages: MessageRecord[],
  keepPrompts: boolean,
  now: number,
): SessionViewState {
  // Pending prompts are only re-sent on a (re)subscribe; other re-fetches keep them.
  const prompts = keepPrompts
    ? { permissions: previous.permissions, question: next.running ? null : previous.question }
    : {};
  const compactionMarker = [...messages].reverse().find(isCompactionMarker)?.id ?? previous.compactionMarker;
  if (!previous.loaded) return { ...next, ...prompts, compactionMarker };

  const ids = new Set(messages.map((m) => m.id));
  const anchor = previous.items.findIndex((item) => {
    const id = recordId(item);
    return id !== null && ids.has(id);
  });
  // Undelivered messages are already re-appended by hydration.
  const prefix = previous.items
    .slice(0, Math.max(anchor, 0))
    .filter((item) => !(item.kind === 'user' && (item.delivery || item.held)));

  // Reusing keys and timings keeps React rows mounted: no flicker or scroll jump.
  const shown = new Map<string, TranscriptItem>();
  for (const item of previous.items) {
    if (item.kind === 'assistant' && !shown.has(item.messageId)) shown.set(item.messageId, item);
  }
  const cleared = new Set(previous.clearedIds);
  const pending = next.pendingIndex === null ? null : next.items[next.pendingIndex];
  const items = [...prefix];
  for (const item of next.items) {
    const id = recordId(item);
    if (id !== null && cleared.has(id)) continue;
    const old = item.kind === 'assistant' ? shown.get(item.messageId) : undefined;
    if (item === pending || item.kind !== 'assistant' || old?.kind !== 'assistant') {
      items.push(item);
      continue;
    }
    shown.delete(item.messageId);
    items.push({ ...item, key: old.key, durationMs: old.durationMs });
  }

  // Errors and command feedback are not persisted: put them back where they were.
  if (anchor >= 0) {
    let after: string | null = null;
    for (const item of previous.items.slice(anchor)) {
      after = recordId(item) ?? after;
      if (item.kind !== 'notice' || !item.key.startsWith('notice-')) continue;
      if (item.tone !== 'error' && item.tone !== 'info') continue;
      // The same reason, restored from the session record.
      if (items.some((shown) => shown.kind === 'notice' && shown.key === LAST_ERROR_KEY && shown.text === item.text)) continue;
      let index = items.length;
      for (let i = items.length - 1; i >= 0; i -= 1) {
        if (recordId(items[i]!) === after) {
          index = i + 1;
          break;
        }
      }
      while (items[index]?.kind === 'notice' && items[index]!.key.startsWith('notice-')) index += 1;
      items.splice(index, 0, item);
    }
  }

  const older = prefix.length > 0;
  const pendingIndex = pending ? items.indexOf(pending) : -1;
  return {
    ...next,
    ...liveState(previous, next, messages, now),
    ...prompts,
    compactionMarker,
    items,
    pendingIndex: pendingIndex >= 0 ? pendingIndex : null,
    clearedIds: previous.clearedIds,
    hasMoreHistory: older ? previous.hasMoreHistory : next.hasMoreHistory,
    oldestMessageId: older ? previous.oldestMessageId : next.oldestMessageId,
  };
}
