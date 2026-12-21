import { describe, expect, it, vi } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { SessionStore } from './sessionStore';

const SID = 'session-1';

function startTurnWithUser(store: SessionStore, now = 1000): void {
  store.dispatch({ type: 'local_send', messageId: 'u1', text: 'hello', now });
}

function tokenDelta(messageId: string, delta: string, now = 1010) {
  return {
    type: 'event' as const,
    event: { type: 'token_delta' as const, session_id: SID, message_id: messageId, delta },
    now,
  };
}

function thinkingDelta(messageId: string, delta: string, now = 1010) {
  return {
    type: 'event' as const,
    event: { type: 'thinking_delta' as const, session_id: SID, message_id: messageId, delta },
    now,
  };
}

describe('SessionStore', () => {
  it('notifies only the streaming item listener on subsequent token_delta updates', () => {
    const store = new SessionStore(SID);
    startTurnWithUser(store);

    const coarseSpy = vi.fn();
    const otherItemSpy = vi.fn();
    store.subscribeCoarse(coarseSpy);
    store.subscribeItem('u1', otherItemSpy);

    // First non-empty token_delta MUST be coarse so extractFinalAssistant runs.
    store.dispatch(tokenDelta('m1', 'Hello', 1010));
    expect(coarseSpy).toHaveBeenCalledTimes(1);
    expect(otherItemSpy).toHaveBeenCalledTimes(0);

    const pending = store.getState().items[store.getState().pendingIndex!]!;
    expect(pending.kind).toBe('assistant');
    const coarseRef = store.getCoarseState();

    const itemSpy = vi.fn();
    store.subscribeItem(pending.key, itemSpy);
    coarseSpy.mockClear();

    // Subsequent non-empty token deltas must NOT trigger coarse notifications.
    store.dispatch(tokenDelta('m1', ' world', 1020));
    store.dispatch(tokenDelta('m1', '!', 1030));

    expect(coarseSpy).toHaveBeenCalledTimes(0);
    expect(otherItemSpy).toHaveBeenCalledTimes(0);
    expect(itemSpy).toHaveBeenCalledTimes(2);
    expect(store.getCoarseState()).toBe(coarseRef);

    const updated = store.getItem(pending.key);
    expect(updated?.kind).toBe('assistant');
    if (updated?.kind === 'assistant') {
      expect(updated.content).toBe('Hello world!');
    }
    expect(store.getState().lastEventAt).toBe(1030);
  });

  it('notifies coarse on the first non-empty token_delta after whitespace-only content', () => {
    const store = new SessionStore(SID);
    startTurnWithUser(store);

    const coarseSpy = vi.fn();
    store.subscribeCoarse(coarseSpy);

    store.dispatch(tokenDelta('m1', '   ', 1010));
    expect(coarseSpy).toHaveBeenCalledTimes(1);
    const pendingKey = store.getState().items[store.getState().pendingIndex!]!.key;

    const itemSpy = vi.fn();
    store.subscribeItem(pendingKey, itemSpy);
    coarseSpy.mockClear();

    // Flipping from whitespace-only (trimmed empty) to non-empty must be coarse.
    store.dispatch(tokenDelta('m1', 'Hi', 1020));
    expect(coarseSpy).toHaveBeenCalledTimes(1);
    expect(itemSpy).toHaveBeenCalledTimes(1);

    coarseSpy.mockClear();
    itemSpy.mockClear();

    // Next token stays non-empty -> narrow item-only notification.
    store.dispatch(tokenDelta('m1', ' there', 1030));
    expect(coarseSpy).toHaveBeenCalledTimes(0);
    expect(itemSpy).toHaveBeenCalledTimes(1);
  });

  it('notifies only the streaming item listener on subsequent thinking_delta updates', () => {
    const store = new SessionStore(SID);
    startTurnWithUser(store);

    const coarseSpy = vi.fn();
    store.subscribeCoarse(coarseSpy);

    // First thinking chunk is coarse (starts pending item, flips thinking from null to non-empty).
    store.dispatch(thinkingDelta('m1', 'Let me think', 1010));
    expect(coarseSpy).toHaveBeenCalledTimes(1);

    const pendingKey = store.getState().items[store.getState().pendingIndex!]!.key;
    const coarseRef = store.getCoarseState();
    const itemSpy = vi.fn();
    const otherSpy = vi.fn();
    store.subscribeItem(pendingKey, itemSpy);
    store.subscribeItem('u1', otherSpy);
    coarseSpy.mockClear();

    store.dispatch(thinkingDelta('m1', ' more carefully', 1020));
    store.dispatch(thinkingDelta('m1', '.', 1030));

    expect(coarseSpy).toHaveBeenCalledTimes(0);
    expect(otherSpy).toHaveBeenCalledTimes(0);
    expect(itemSpy).toHaveBeenCalledTimes(2);
    expect(store.getCoarseState()).toBe(coarseRef);

    const updated = store.getItem(pendingKey);
    expect(updated?.kind).toBe('assistant');
    if (updated?.kind === 'assistant') {
      expect(updated.thinking).toBe('Let me think more carefully.');
    }
  });

  it('does not notify coarse listeners via server wrapper for in-place deltas', () => {
    const store = new SessionStore(SID);
    startTurnWithUser(store);

    store.dispatch({
      type: 'server',
      message: { kind: 'event', type: 'token_delta', session_id: SID, message_id: 'm1', delta: 'A' },
      now: 1010,
    });
    const pendingKey = store.getState().items[store.getState().pendingIndex!]!.key;
    const coarseRef = store.getCoarseState();
    const coarseSpy = vi.fn();
    const itemSpy = vi.fn();
    store.subscribeCoarse(coarseSpy);
    store.subscribeItem(pendingKey, itemSpy);

    store.dispatch({
      type: 'server',
      message: { kind: 'event', type: 'token_delta', session_id: SID, message_id: 'm1', delta: 'B' },
      now: 1020,
    });

    expect(coarseSpy).toHaveBeenCalledTimes(0);
    expect(itemSpy).toHaveBeenCalledTimes(1);
    expect(store.getCoarseState()).toBe(coarseRef);
  });

  it('notifies coarse listeners and advances getCoarseState on structural events', () => {
    const store = new SessionStore(SID);
    const coarseSpy = vi.fn();
    store.subscribeCoarse(coarseSpy);

    // local_send
    startTurnWithUser(store, 1000);
    expect(coarseSpy).toHaveBeenCalledTimes(1);
    const afterSend = store.getCoarseState();

    // tool_started
    store.dispatch({
      type: 'event',
      event: {
        type: 'tool_started',
        session_id: SID,
        message_id: 'm1',
        call_id: 'c1',
        tool_name: 'read_file',
        arguments: { path: 'a.ts' },
      },
      now: 1010,
    });
    expect(coarseSpy).toHaveBeenCalledTimes(2);
    expect(store.getCoarseState()).not.toBe(afterSend);
    const afterToolStart = store.getCoarseState();

    // tool_completed
    store.dispatch({
      type: 'event',
      event: {
        type: 'tool_completed',
        session_id: SID,
        message_id: 'm1',
        call_id: 'c1',
        output: 'ok',
        is_error: false,
      },
      now: 1020,
    });
    expect(coarseSpy).toHaveBeenCalledTimes(3);
    expect(store.getCoarseState()).not.toBe(afterToolStart);
    const afterToolComplete = store.getCoarseState();

    // turn_completed
    store.dispatch({
      type: 'event',
      event: { type: 'turn_completed', session_id: SID, duration_ms: 30 },
      now: 1030,
    });
    expect(coarseSpy).toHaveBeenCalledTimes(4);
    expect(store.getCoarseState()).not.toBe(afterToolComplete);
    const afterTurnComplete = store.getCoarseState();

    // error_occurred
    store.dispatch({
      type: 'event',
      event: { type: 'error_occurred', session_id: SID, message: 'boom' },
      now: 1040,
    });
    expect(coarseSpy).toHaveBeenCalledTimes(5);
    expect(store.getCoarseState()).not.toBe(afterTurnComplete);
    const afterError = store.getCoarseState();

    // hydrate
    const messages: MessageRecord[] = [
      { id: 'h1', session_id: SID, role: 'user', content: 'hi', thinking: null, token_usage: null, created_at: '2026-01-01T00:00:00Z' },
    ];
    const session: SessionRecord = {
      id: SID,
      project_id: 'proj-1',
      parent_session_id: null,
      title: 'Test',
      status: 'idle',
      agent: 'default',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    store.dispatch({ type: 'hydrate', messages, session, now: 1050, hasMore: false });
    expect(coarseSpy).toHaveBeenCalledTimes(6);
    expect(store.getCoarseState()).not.toBe(afterError);
    const afterHydrate = store.getCoarseState();

    // reset
    store.dispatch({ type: 'reset', sessionId: 'session-2' });
    expect(coarseSpy).toHaveBeenCalledTimes(7);
    expect(store.getCoarseState()).not.toBe(afterHydrate);
    expect(store.getCoarseState().sessionId).toBe('session-2');
    expect(store.getItem('h1')).toBeUndefined();
  });

  it('stops notifying after unsubscribe and cleans up empty item listener sets', () => {
    const store = new SessionStore(SID);
    startTurnWithUser(store);
    store.dispatch(tokenDelta('m1', 'A', 1010));
    const pendingKey = store.getState().items[store.getState().pendingIndex!]!.key;

    const coarseSpy = vi.fn();
    const itemSpy = vi.fn();
    const unsubCoarse = store.subscribeCoarse(coarseSpy);
    const unsubItem = store.subscribeItem(pendingKey, itemSpy);

    unsubCoarse();
    unsubItem();

    const itemListeners = (store as unknown as { itemListeners: Map<string, Set<() => void>> }).itemListeners;
    expect(itemListeners.has(pendingKey)).toBe(false);

    store.dispatch(tokenDelta('m1', 'B', 1020));
    store.dispatch({ type: 'reset', sessionId: SID });

    expect(itemSpy).toHaveBeenCalledTimes(0);
    expect(coarseSpy).toHaveBeenCalledTimes(0);
  });

  it('is a no-op when reducer returns the same state reference', () => {
    const store = new SessionStore(SID);
    const coarseSpy = vi.fn();
    store.subscribeCoarse(coarseSpy);

    store.dispatch({
      type: 'event',
      event: { type: 'token_delta', session_id: 'other-session', message_id: 'm1', delta: 'ignored' },
      now: 1010,
    });
    expect(coarseSpy).toHaveBeenCalledTimes(0);
  });
});
