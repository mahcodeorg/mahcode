// The daemon's list of messages a running turn has not picked up yet, applied
// to the transcript: they show on every client and after a reload.

import type { SystemEvent } from '../api/types';
import type { SessionViewState, TranscriptItem } from './state';

type WaitingEvent = Extract<SystemEvent, { type: 'waiting_messages_changed' }>;

/** Replace the items, keeping `pendingIndex` on the same streaming row. */
function withItems(state: SessionViewState, items: TranscriptItem[]): SessionViewState {
  const pending = state.pendingIndex === null ? undefined : state.items[state.pendingIndex];
  const index = pending ? items.indexOf(pending) : -1;
  return { ...state, items, pendingIndex: index >= 0 ? index : null };
}

export function applyWaiting(state: SessionViewState, event: WaitingEvent): SessionViewState {
  const listed = new Set(event.messages.map((m) => m.id));
  const gone = new Set(state.waiting.filter((m) => !listed.has(m.id)).map((m) => m.id));
  const taken = new Set(event.taken ?? []);
  const items = state.items.flatMap((item): TranscriptItem[] => {
    if (item.kind !== 'user' || !gone.has(item.key)) return [item];
    if (taken.has(item.key)) {
      const { delivery: _delivery, mirrored: _mirrored, ...rest } = item;
      return [rest];
    }
    // Refused: its sender is told and queues it; a copy just disappears.
    return item.mirrored ? [] : [item];
  });
  const shown = new Set(items.map((item) => item.key));
  for (const message of event.messages) {
    if (shown.has(message.id)) continue;
    items.push({ kind: 'user', key: message.id, text: message.content, delivery: 'steering', mirrored: true });
  }
  return { ...withItems(state, items), waiting: event.messages };
}

/** The run is over: nothing is waiting for it, and copies go with it. */
export function clearWaiting(state: SessionViewState): SessionViewState {
  if (state.waiting.length === 0) return state;
  const items = state.items.filter((item) => !(item.kind === 'user' && item.mirrored && item.delivery));
  return { ...withItems(state, items), waiting: [] };
}
