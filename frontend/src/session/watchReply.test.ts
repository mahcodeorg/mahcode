import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SystemEvent } from '../api/types';
import { SessionStore } from './sessionStore';
import { REPLY_QUIET_MS, watchReply } from './watchReply';

let store: SessionStore;
let said: boolean[];
let stop: () => void;
const listening = () => (store as unknown as { itemListeners: Map<string, unknown> }).itemListeners.size;

const event = (body: Record<string, unknown>) =>
  store.dispatch({ type: 'event', event: { session_id: 's1', ...body } as SystemEvent, now: Date.now() });
const delta = (text: string, id = 'm1') => event({ type: 'token_delta', message_id: id, delta: text });
const status = (value: string) => event({ type: 'session_status_changed', status: value });

beforeEach(() => {
  vi.useFakeTimers();
  store = new SessionStore('s1');
  said = [];
  status('running');
  stop = watchReply(store, (talking) => said.push(talking));
});

afterEach(() => {
  stop();
  vi.useRealTimers();
});

describe('watchReply', () => {
  it('talks while the text grows, through chunks the pane never sees', () => {
    delta('Here');
    let coarse = 0;
    store.subscribeCoarse(() => (coarse += 1));
    delta(' is');
    delta(' a week');
    expect(said).toEqual([true]);
    expect(coarse).toBe(0);
  });

  it('closes the mouth in a pause and opens it again', () => {
    delta('Here');
    delta(' is');
    vi.advanceTimersByTime(REPLY_QUIET_MS);
    delta(' more');
    expect(said).toEqual([true, false, true]);
  });

  it.each([
    ['the reply ends', () => event({ type: 'turn_completed', duration_ms: 10 })],
    ['the turn is stopped', () => status('idle')],
    ['the turn fails', () => event({ type: 'error_occurred', message: 'no' })],
  ])('stops at once when %s', (_, end) => {
    delta('Here');
    delta(' is');
    end();
    expect(said).toEqual([true, false]);
    expect(listening()).toBe(0);
  });

  it('follows the next step of the turn', () => {
    delta('Let me look.');
    event({ type: 'tool_started', message_id: 'm1', call_id: 'c1', tool_name: 'read', arguments: {} });
    delta('Here', 'm2');
    delta(' is', 'm2');
    expect(said.at(-1)).toBe(true);
    expect(listening()).toBe(1);
  });

  it('starts over when a request is retried', () => {
    delta('A long first try');
    delta(' that fails');
    event({ type: 'provider_retry', message_id: 'm1', attempt: 1, max_retries: 3, error: 'no', retry_in_seconds: 1 });
    delta('Again');
    delta(', now');
    expect(said.at(-1)).toBe(true);
  });

  it('does not count text that was already there', () => {
    delta('Already written');
    stop();
    said = [];
    stop = watchReply(store, (talking) => said.push(talking));
    expect(said).toEqual([]);
  });

  it('lets go of everything when stopped', () => {
    delta('Here');
    delta(' is');
    stop();
    delta(' more');
    expect(said).toEqual([true, false]);
    expect(listening()).toBe(0);
  });
});
