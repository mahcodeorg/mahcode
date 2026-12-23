import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord, SystemEvent } from '../api/types';
import { applyEvent, sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';
import { projectTurns } from './turns';

const event = (body: Record<string, unknown>) => ({ session_id: 's1', ...body }) as unknown as SystemEvent;
const apply = (state: SessionViewState, ...events: Record<string, unknown>[]) =>
  events.reduce<SessionViewState>((s, e) => applyEvent(s, event(e), 1000), state);

const steer = (state: SessionViewState) => sessionReducer(state, { type: 'local_steer', steerId: 'u2', text: 'also' });
const accept = (state: SessionViewState) =>
  sessionReducer(state, { type: 'server', message: { kind: 'steer_accepted', steer_id: 'u2' }, now: 2000 });

const start = (): SessionViewState =>
  sessionReducer(
    { ...initialSessionState('s1'), loaded: true },
    { type: 'local_send', messageId: 'u1', text: 'go', now: 1 },
  );
const tool = { type: 'tool_started', message_id: 'a1', call_id: 'c1', tool_name: 'bash', arguments: {} };
const keys = (state: SessionViewState) => state.items.map((i) => (i.kind === 'assistant' ? i.messageId : i.key));

describe('a message waiting to be picked up', () => {
  it('stays below the current step, which keeps running', () => {
    const state = apply(steer(start()), tool);
    expect(keys(state)).toEqual(['u1', 'a1', 'u2']);
    expect(projectTurns(state.items, { running: true }).map((t) => t.status)).toEqual(['running', 'completed']);
  });

  it('sits above the step that answers it once taken', () => {
    const done = { type: 'tool_completed', message_id: 'a1', call_id: 'c1', is_error: false, output: 'ok' };
    const state = apply(accept(apply(steer(start()), tool, done)), {
      type: 'token_delta',
      message_id: 'a2',
      delta: 'Seen.',
    });
    expect(keys(state)).toEqual(['u1', 'a1', 'u2', 'a2']);
  });

  it('keeps the answer to a mid-answer message apart from that answer', () => {
    const token = (message_id: string, delta: string) => ({ type: 'token_delta', message_id, delta });
    const state = apply(accept(steer(apply(start(), token('a1', 'Done.')))), token('a2', 'More.'));
    expect(keys(state)).toEqual(['u1', 'a1', 'u2', 'a2']);
  });

  const record = (status: SessionRecord['status']) => ({ id: 's1', status }) as SessionRecord;
  const resync = (state: SessionViewState, status: SessionRecord['status'], messages: MessageRecord[] = []) =>
    sessionReducer(state, { type: 'hydrate', messages, session: record(status), now: 3000 });

  it('keeps waiting through a re-fetch of the running turn', () => {
    const state = resync(steer(apply(start(), { type: 'token_delta', message_id: 'a1', delta: 'x' })), 'running');
    expect(state.items.at(-1)).toMatchObject({ key: 'u2', delivery: 'steering' });
  });

  it('is queued again when its turn is gone, and a late rejection cannot queue it twice', () => {
    let state = resync(steer(start()), 'faulted');
    expect(state.items.at(-1)).toMatchObject({ key: 'u2', delivery: 'queued' });
    state = sessionReducer(state, { type: 'dequeue', key: 'u2', now: 4000 });
    state = sessionReducer(state, {
      type: 'server',
      message: { kind: 'steer_rejected', steer_id: 'u2', reason: 'late' },
      now: 4001,
    });
    expect(state.items.at(-1)).toMatchObject({ key: 'u2', delivery: 'sending' });
  });
});
