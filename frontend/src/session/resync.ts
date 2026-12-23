// Merging a freshly fetched latest history page into an already loaded
// transcript (reconnect, app resume, history-changed): older pages the user
// scrolled back to, row keys and local-only rows survive the re-fetch.

import type { MessageRecord } from '../api/types';
import type { SessionViewState, TranscriptItem } from './state';

/** Persisted message id behind a row; null for rows that exist only locally. */
function recordId(item: TranscriptItem): string | null {
  if (item.kind === 'assistant') return item.messageId;
  if (item.kind === 'user') return item.delivery ? null : item.key;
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

export function mergeResync(
  previous: SessionViewState,
  next: SessionViewState,
  messages: MessageRecord[],
  keepPrompts: boolean,
): SessionViewState {
  // Pending prompts are only re-sent on a (re)subscribe; other re-fetches keep them.
  const prompts = keepPrompts
    ? { permissions: previous.permissions, question: next.running ? null : previous.question }
    : {};
  if (!previous.loaded) return { ...next, ...prompts };

  const ids = new Set(messages.map((m) => m.id));
  const anchor = previous.items.findIndex((item) => {
    const id = recordId(item);
    return id !== null && ids.has(id);
  });
  // Undelivered messages are already re-appended by hydration.
  const prefix = previous.items
    .slice(0, Math.max(anchor, 0))
    .filter((item) => !(item.kind === 'user' && item.delivery));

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
    ...prompts,
    items,
    pendingIndex: pendingIndex >= 0 ? pendingIndex : null,
    clearedIds: previous.clearedIds,
    hasMoreHistory: older ? previous.hasMoreHistory : next.hasMoreHistory,
    oldestMessageId: older ? previous.oldestMessageId : next.oldestMessageId,
  };
}
