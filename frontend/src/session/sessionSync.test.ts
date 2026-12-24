import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/errors';
import type { MessageRecord, ServerMessage, SessionRecord } from '../api/types';
import type { ConnectionState } from '../api/ws';
import { SessionStore } from './sessionStore';
import { ACK_TIMEOUT_MS, RETRY_DELAYS_MS, startSessionSync, type SessionSync } from './sessionSync';

const msg = (id: string, role: 'user' | 'assistant', content = id) =>
  ({ id, session_id: 's1', role, content, tool_calls: [], created_at: '2026-12-23T00:00:00Z' }) as unknown as MessageRecord;
const delta = (id: string, text: string): ServerMessage => ({
  kind: 'event',
  type: 'token_delta',
  session_id: 's1',
  message_id: id,
  delta: text,
});
const userAdded = (id: string, content = id): ServerMessage => ({
  kind: 'event',
  type: 'user_message_added',
  session_id: 's1',
  message_id: id,
  content,
});
const ack: ServerMessage = { kind: 'subscribed', session_id: 's1' };

/** A daemon with a paged message table and a socket driven by hand. */
function setup(state: ConnectionState = 'open') {
  const db = { messages: [msg('m1', 'user')], status: 'idle', failures: 0, hold: null as Promise<void> | null };
  const listeners = new Set<(m: ServerMessage) => void>();
  const states = new Set<(s: ConnectionState, attempt: number) => void>();
  const resumes = new Set<() => void>();
  const socket = {
    connectionState: state,
    subscribe: vi.fn(),
    onMessage: (l: (m: ServerMessage) => void) => (listeners.add(l), () => void listeners.delete(l)),
    onState: (l: (s: ConnectionState, attempt: number) => void) => {
      states.add(l);
      l(socket.connectionState, 0);
      return () => void states.delete(l);
    },
    onResume: (l: () => void) => (resumes.add(l), () => void resumes.delete(l)),
  };
  const api = {
    listMessagesPage: vi.fn(async (_id: string, limit = 20, before?: string) => {
      if (db.failures > 0) {
        db.failures -= 1;
        throw new ApiError('Cannot reach server', 0);
      }
      const end = before ? db.messages.findIndex((m) => m.id === before) : db.messages.length;
      const start = Math.max(0, end - limit);
      const page = { messages: db.messages.slice(start, end), hasMore: start > 0 };
      await db.hold;
      return page;
    }),
    getSession: vi.fn(async () => ({ id: 's1', status: db.status }) as unknown as SessionRecord),
  };
  const store = new SessionStore('s1');
  const onError = vi.fn();
  let sync: SessionSync | null = null;
  return {
    db,
    api,
    socket,
    store,
    onError,
    start: () => (sync = startSessionSync({ api, socket, sessionId: 's1', store, onError, onHydrated: () => {} })),
    stop: () => sync?.dispose(),
    emit: (m: ServerMessage) => listeners.forEach((l) => l(m)),
    connection: (next: ConnectionState) => {
      socket.connectionState = next;
      states.forEach((l) => l(next, 0));
    },
    resume: () => resumes.forEach((l) => l()),
    keys: () => store.getState().items.map((i) => i.key),
    text: () => store.getState().items.map((i) => (i.kind === 'user' ? i.text : i.kind === 'assistant' ? i.content : i.text)),
  };
}

const tick = (ms = 20) => vi.advanceTimersByTimeAsync(ms);

async function loaded() {
  const h = setup();
  h.start();
  h.emit(ack);
  await tick();
  return h;
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('failed history load', () => {
  it('retries with backoff and keeps the events buffered meanwhile', async () => {
    const h = setup();
    h.db.failures = 2;
    h.start();
    h.emit(ack);
    h.emit(userAdded('m2'));
    await tick(RETRY_DELAYS_MS[0]! + RETRY_DELAYS_MS[1]! + 50);
    expect(h.keys()).toEqual(['m1', 'm2']);
    expect(h.onError).toHaveBeenLastCalledWith(null);
  });

  it('keeps live events on a shown transcript while a re-fetch is failing', async () => {
    const h = await loaded();
    h.db.failures = 1;
    h.resume();
    h.emit(ack);
    h.emit(userAdded('m2'));
    await tick();
    expect(h.keys()).toEqual(['m1', 'm2']);
    h.db.messages.push(msg('m2', 'user'), msg('a1', 'assistant'));
    await tick(RETRY_DELAYS_MS[0]!);
    expect(h.keys()).toEqual(['m1', 'm2', 'a1']);
    expect(h.onError).not.toHaveBeenCalledWith('Cannot reach server');
  });

  it('gives up after a bounded number of attempts, and a resume starts over', async () => {
    const h = setup();
    h.db.failures = 100;
    h.start();
    h.emit(ack);
    await tick(600_000);
    expect(h.api.listMessagesPage).toHaveBeenCalledTimes(RETRY_DELAYS_MS.length + 1);
    h.db.failures = 0;
    h.resume();
    h.emit(ack);
    await tick();
    expect(h.keys()).toEqual(['m1']);
  });
});

describe('missing acknowledgement', () => {
  it('fetches anyway after a reconnect', async () => {
    const h = await loaded();
    h.connection('closed');
    h.connection('open');
    h.db.messages.push(msg('a1', 'assistant'));
    h.emit({ kind: 'watching', session_ids: ['other'] });
    await tick(ACK_TIMEOUT_MS + 20);
    expect(h.keys()).toEqual(['m1', 'a1']);
  });

  it('does not fetch twice for `subscribed` followed by `watching`', async () => {
    const h = setup();
    h.start();
    h.emit(ack);
    h.emit({ kind: 'watching', session_ids: ['s1'] });
    await tick(ACK_TIMEOUT_MS * 2);
    expect(h.api.listMessagesPage).toHaveBeenCalledTimes(1);
  });
});

describe('resume', () => {
  it('re-subscribes and re-fetches although the socket stayed open', async () => {
    const h = await loaded();
    h.db.messages.push(msg('a1', 'assistant', 'the last message'));
    h.socket.subscribe.mockClear();
    h.resume();
    h.resume();
    expect(h.socket.subscribe).toHaveBeenCalledTimes(1);
    h.emit(ack);
    await tick();
    expect(h.text()).toEqual(['m1', 'the last message']);
  });

  it('keeps scrolled-back history, row keys and queued messages', async () => {
    const h = setup();
    h.db.messages = Array.from({ length: 30 }, (_, i) => msg(`m${i}`, i % 2 ? 'assistant' : 'user'));
    h.start();
    h.emit(ack);
    await tick();
    const older = await h.api.listMessagesPage('s1', 20, 'm10');
    h.store.dispatch({ type: 'prepend_history', messages: older.messages, hasMore: older.hasMore, now: 0 });
    h.store.dispatch({ type: 'local_send', messageId: 'q', text: 'queued', now: 0 });
    h.store.dispatch({ type: 'server', message: { kind: 'steer_rejected', steer_id: 'q', reason: 'idle' }, now: 0 });
    h.store.dispatch({ type: 'local_notice', text: 'boom', tone: 'error' });
    const before = h.keys();
    h.db.messages.push(msg('new', 'user'));
    h.resume();
    h.emit(ack);
    await tick();
    expect(h.keys()).toEqual([...before.slice(0, -2), before.at(-1), 'new', 'q']);
    expect(h.store.getState().hasMoreHistory).toBe(false);
  });

  it('pages back to close the gap after a long absence', async () => {
    const h = await loaded();
    h.db.messages.push(...Array.from({ length: 50 }, (_, i) => msg(`n${i}`, 'user')));
    h.resume();
    h.emit(ack);
    await tick();
    expect(h.keys()).toEqual(h.db.messages.map((m) => m.id));
  });

  it('keeps a streaming step, then re-fetches it whole when the turn ends', async () => {
    const h = await loaded();
    h.db.status = 'running';
    h.emit({ kind: 'event', type: 'session_status_changed', session_id: 's1', status: 'running' });
    h.emit(delta('a1', 'Hel'));
    await tick();
    h.resume();
    h.emit(ack);
    await tick();
    h.emit(delta('a1', ' world'));
    await tick();
    expect(h.text()).toEqual(['m1', 'Hel world']);
    h.db.status = 'idle';
    h.db.messages.push(msg('a1', 'assistant', 'Hello world'));
    h.emit({ kind: 'event', type: 'session_status_changed', session_id: 's1', status: 'idle' });
    await tick();
    expect(h.text()).toEqual(['m1', 'Hello world']);
  });

  it('appends summary progress held during the re-fetch exactly once', async () => {
    const h = await loaded();
    h.db.status = 'running';
    const progress = (delta: string): ServerMessage => ({
      kind: 'event',
      type: 'session_summary_progress',
      session_id: 's1',
      delta,
      thinking: false,
    });
    h.emit({ kind: 'event', type: 'session_status_changed', session_id: 's1', status: 'running' });
    h.emit({ kind: 'event', type: 'compaction_started', session_id: 's1' });
    h.emit(progress('Sum'));
    h.resume();
    h.emit(progress('ma'));
    h.emit(ack);
    h.emit(progress('ry'));
    await tick();
    expect(h.store.getState().compacting).toBe(true);
    expect(h.store.getState().summaryProgress).toMatchObject({ writing: true });
  });

  it('does not bring back a cleared transcript', async () => {
    const h = await loaded();
    h.store.dispatch({ type: 'local_clear' });
    h.resume();
    h.emit(ack);
    await tick();
    expect(h.keys()).toEqual([]);
  });
});

describe('replay', () => {
  it('does not duplicate what the fetched history already holds', async () => {
    const h = setup();
    h.db.messages.push(msg('a1', 'assistant', 'done'));
    h.start();
    h.emit(ack);
    h.emit(userAdded('m1'));
    h.emit(delta('a1', 'one'));
    await tick();
    h.emit(delta('a1', 'late'));
    await tick();
    expect(h.text()).toEqual(['m1', 'done']);
  });

  it('does not let a history-changed re-fetch overwrite newer events', async () => {
    const h = await loaded();
    let release = () => {};
    h.db.hold = new Promise<void>((resolve) => (release = resolve));
    h.emit({ kind: 'event', type: 'session_history_changed', session_id: 's1' });
    h.emit(userAdded('m2'));
    release();
    await tick();
    expect(h.keys()).toEqual(['m1', 'm2']);
  });
});
