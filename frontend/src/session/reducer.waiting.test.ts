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

describe("the daemon's waiting list", () => {
  const list = (messages: string[], taken: string[] = []) => ({
    type: 'waiting_messages_changed',
    messages: messages.map((id) => ({ id, content: 'also', can_force: true, forcing: false })),
    taken,
  });
  const running = () => apply(start(), tool);

  it('shows the message on a client that did not send it, until it is taken', () => {
    let state = apply(running(), list(['u2']));
    expect(state.items.at(-1)).toMatchObject({ key: 'u2', delivery: 'steering', mirrored: true });
    state = apply(state, list([], ['u2']));
    expect(state.items.at(-1)).toEqual({ kind: 'user', key: 'u2', text: 'also' });
    expect(state.waiting).toEqual([]);
  });

  it('drops the copy when the turn ends or refuses it, so it is never sent twice', () => {
    for (const end of [list([]), { type: 'session_status_changed', status: 'idle' }]) {
      const state = apply(running(), list(['u2']), end);
      expect(keys(state)).toEqual(['u1', 'a1']);
      expect(state.pendingIndex === null || keys(state)[state.pendingIndex] === 'a1').toBe(true);
    }
  });

  it('does not add the sender a second bubble, and marks a forced call neutral', () => {
    const state = apply(steer(running()), list(['u2']), {
      type: 'tool_completed',
      message_id: 'a1',
      call_id: 'c1',
      is_error: true,
      output: "interrupted by the user's message",
    });
    expect(keys(state)).toEqual(['u1', 'a1', 'u2']);
    expect(state.items[1]).toMatchObject({ tools: [{ isError: false, steered: 'interrupted' }] });
  });
});
