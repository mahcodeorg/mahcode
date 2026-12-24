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
  const listed = new Map(event.messages.map((m) => [m.id, m]));
  const gone = new Set(state.waiting.filter((m) => !listed.has(m.id)).map((m) => m.id));
  const taken = new Set(event.taken ?? []);
  const items = state.items.flatMap((item): TranscriptItem[] => {
    if (item.kind !== 'user') return [item];
    if (taken.has(item.key)) {
      const { delivery: _delivery, mirrored: _mirrored, held: _held, ...rest } = item;
      return [rest];
    }
    if (listed.get(item.key)?.after_compaction) return [item.held ? item : { ...item, held: true }];
    if (!gone.has(item.key)) return [item];
    // Refused: its sender is told and queues it; a copy, or a held message
    // that was taken back, just disappears.
    return item.mirrored || item.held ? [] : [item];
  });
  const shown = new Set(items.map((item) => item.key));
  for (const message of event.messages) {
    if (shown.has(message.id)) continue;
    const held = message.after_compaction ? { held: true } : {};
    items.push({ kind: 'user', key: message.id, text: message.content, delivery: 'steering', mirrored: true, ...held });
  }
  return { ...withItems(state, items), waiting: event.messages };
}

/**
 * The run is over: nothing is waiting for it, and copies go with it. Messages
 * held for a compaction outlive it.
 */
export function clearWaiting(state: SessionViewState): SessionViewState {
  const held = state.waiting.filter((m) => m.after_compaction);
  if (state.waiting.length === held.length) return state;
  const items = state.items.filter((item) => !(item.kind === 'user' && item.mirrored && item.delivery && !item.held));
  return { ...withItems(state, items), waiting: held };
}

/** A held message reached the transcript: it goes below what happened since. */
export function placeDelivered(state: SessionViewState, key: string): SessionViewState {
  const item = state.items.find((i) => i.kind === 'user' && i.key === key);
  if (!item || item.kind !== 'user') return state;
  const { delivery: _delivery, mirrored: _mirrored, held: _held, ...rest } = item;
  return withItems(state, [...state.items.filter((i) => i !== item), rest]);
}

/** Forget held messages before the daemon's re-sent list is applied. */
export function dropHeld(state: SessionViewState): SessionViewState {
  if (!state.items.some((i) => i.kind === 'user' && i.held)) return state;
  const items = state.items.filter((i) => !(i.kind === 'user' && i.held));
  return { ...withItems(state, items), waiting: state.waiting.filter((m) => !m.after_compaction) };
}
