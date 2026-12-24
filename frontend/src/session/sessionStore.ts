// External store wrapping `sessionReducer` with narrow per-item subscriptions.
// In-place streaming deltas (`token_delta` / `thinking_delta`) update only the
// affected item's listeners, leaving coarse subscribers (`SessionPane`,
// `Transcript`, sibling rows) untouched until a structural change occurs.

import { sessionReducer, type SessionAction } from './reducer';
import { initialSessionState, type SessionViewState, type TranscriptItem } from './state';

function isStreamingDeltaAction(action: SessionAction): boolean {
  if (action.type === 'event') {
    return action.event.type === 'token_delta' || action.event.type === 'thinking_delta';
  }
  if (action.type === 'server' && action.message.kind === 'event') {
    return action.message.type === 'token_delta' || action.message.type === 'thinking_delta';
  }
  return false;
}

function isInPlaceStreamingDelta(
  prev: SessionViewState,
  next: SessionViewState,
  action: SessionAction,
): boolean {
  if (!isStreamingDeltaAction(action)) return false;
  if (prev.pendingIndex === null || next.pendingIndex !== prev.pendingIndex) return false;
  if (prev.items.length !== next.items.length) return false;

  const prevItem = prev.items[prev.pendingIndex];
  const nextItem = next.items[next.pendingIndex];
  if (!prevItem || !nextItem || prevItem === nextItem) return false;
  if (prevItem.kind !== 'assistant' || nextItem.kind !== 'assistant') return false;
  if (prevItem.key !== nextItem.key) return false;
  if (!prevItem.streaming || !nextItem.streaming) return false;
  if (prevItem.tools !== nextItem.tools) return false;

  // The first non-empty content chunk can promote the message to
  // `finalAssistantItem` in `projectTurns`, so that transition must be coarse.
  if ((prevItem.content.trim().length > 0) !== (nextItem.content.trim().length > 0)) return false;
  if (Boolean(prevItem.thinking) !== Boolean(nextItem.thinking)) return false;

  return (
    prev.running === next.running &&
    prev.loaded === next.loaded &&
    prev.title === next.title &&
    prev.retry === next.retry &&
    prev.phase?.kind === next.phase?.kind &&
    prev.compacting === next.compacting &&
    prev.compactingSince === next.compactingSince &&
    prev.turnStartedAt === next.turnStartedAt &&
    prev.migration === next.migration &&
    prev.handoff === next.handoff &&
    prev.permissions === next.permissions &&
    prev.question === next.question &&
    prev.usage === next.usage &&
    prev.lastInputTokens === next.lastInputTokens &&
    prev.lastContextWindow === next.lastContextWindow &&
    prev.hasMoreHistory === next.hasMoreHistory &&
    prev.oldestMessageId === next.oldestMessageId &&
    prev.subagents === next.subagents &&
    prev.summaryProgress === next.summaryProgress &&
    prev.handoffSince === next.handoffSince &&
    prev.migrationSince === next.migrationSince &&
    prev.parentSessionId === next.parentSessionId
  );
}

export class SessionStore {
  private state: SessionViewState;
  private coarseState: SessionViewState;
  private itemsByKey = new Map<string, TranscriptItem>();
  private coarseListeners = new Set<() => void>();
  private itemListeners = new Map<string, Set<() => void>>();

  constructor(sessionId: string | null = null) {
    const initial = initialSessionState(sessionId);
    this.state = initial;
    this.coarseState = initial;
  }

  dispatch = (action: SessionAction): void => {
    const prev = this.state;
    const next = sessionReducer(prev, action);
    if (next === prev) return;

    if (isInPlaceStreamingDelta(prev, next, action)) {
      const nextItem = next.items[next.pendingIndex!]!;
      this.state = next;
      this.itemsByKey.set(nextItem.key, nextItem);
      this.notifyItem(nextItem.key);
      return;
    }

    const prevItems = this.itemsByKey;
    const nextItems = new Map<string, TranscriptItem>();
    const changedKeys: string[] = [];

    for (const item of next.items) {
      nextItems.set(item.key, item);
      if (prevItems.get(item.key) !== item) {
        changedKeys.push(item.key);
      }
    }
    for (const key of prevItems.keys()) {
      if (!nextItems.has(key)) {
        changedKeys.push(key);
      }
    }

    this.state = next;
    this.coarseState = next;
    this.itemsByKey = nextItems;

    for (const listener of Array.from(this.coarseListeners)) {
      listener();
    }
    for (const key of changedKeys) {
      this.notifyItem(key);
    }
  };

  getState = (): SessionViewState => this.state;

  getCoarseState = (): SessionViewState => this.coarseState;

  getItem = (key: string): TranscriptItem | undefined => this.itemsByKey.get(key);

  subscribeCoarse = (listener: () => void): (() => void) => {
    this.coarseListeners.add(listener);
    return () => {
      this.coarseListeners.delete(listener);
    };
  };

  subscribeItem = (key: string, listener: () => void): (() => void) => {
    let listeners = this.itemListeners.get(key);
    if (!listeners) {
      listeners = new Set();
      this.itemListeners.set(key, listeners);
    }
    listeners.add(listener);
    return () => {
      const current = this.itemListeners.get(key);
      if (!current) return;
      current.delete(listener);
      if (current.size === 0) {
        this.itemListeners.delete(key);
      }
    };
  };

  private notifyItem(key: string): void {
    const listeners = this.itemListeners.get(key);
    if (!listeners) return;
    for (const listener of Array.from(listeners)) {
      listener();
    }
  }
}
