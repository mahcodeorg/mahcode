import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord, SystemEvent } from '../api/types';
import { applyEvent, queuedMessages, sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState, type UserItem } from './state';

const event = (body: Record<string, unknown>) => ({ session_id: 's1', ...body }) as unknown as SystemEvent;
const apply = (state: SessionViewState, ...events: Record<string, unknown>[]) =>
  events.reduce<SessionViewState>((s, e) => applyEvent(s, event(e), 1000), state);

const held = (id: string, content: string) => ({ id, content, can_force: false, forcing: false, after_compaction: true });
const listed = (...entries: ReturnType<typeof held>[]) => ({ type: 'waiting_messages_changed', messages: entries });
const loaded = (): SessionViewState => ({ ...initialSessionState('s1'), loaded: true });
const compacting = () =>
  apply(loaded(), { type: 'session_status_changed', status: 'running' }, { type: 'compaction_started' });
const users = (state: SessionViewState) => state.items.filter((i): i is UserItem => i.kind === 'user');
const idle = { type: 'session_status_changed', status: 'idle' };
const record = (status: SessionRecord['status'], extra: Partial<SessionRecord> = {}) =>
  ({ id: 's1', status, ...extra }) as SessionRecord;
const hydrate = (state: SessionViewState, session: SessionRecord, messages: MessageRecord[] = [], keepPrompts = false) =>
  sessionReducer(state, { type: 'hydrate', messages, session, now: 3000, keepPrompts });
const row = (id: string, content: string) =>
  ({ id, session_id: 's1', role: 'user', content, created_at: '2026-12-24T00:00:00Z' }) as unknown as MessageRecord;

/** Sent from this client while the compaction runs, and held by the daemon. */
const sent = () => {
  const steered = sessionReducer(compacting(), { type: 'local_steer', steerId: 'u1', text: 'hello' });
  const accepted = sessionReducer(steered, { type: 'server', message: { kind: 'steer_accepted', steer_id: 'u1' }, now: 2000 });
  return apply(accepted, listed(held('u1', 'hello')));
};

describe('a message held for a compaction', () => {
  it('stays when the compaction ends and the session is briefly idle', () => {
    const state = apply(sent(), { type: 'error_occurred', message: 'Compaction failed' }, idle);
    expect(users(state)).toMatchObject([{ key: 'u1', held: true }]);
    expect(state.waiting).toHaveLength(1);
    expect(queuedMessages(state)).toEqual([]);
  });

  it('moves below the compaction notes once delivered', () => {
    const state = apply(
      sent(),
      { type: 'compaction_completed', compacted_message_count: 4, tokens_before: 9, tokens_after: 1, summary: 'S' },
      idle,
      { type: 'user_message_added', message_id: 'u1', content: 'hello' },
      { ...listed(), taken: ['u1'] },
    );
    expect(state.items.at(-1)).toEqual({ kind: 'user', key: 'u1', text: 'hello' });
    expect(state.waiting).toEqual([]);
  });

  it('disappears everywhere once taken back', () => {
    expect(users(apply(sent(), listed()))).toEqual([]);
  });

  it('shows after a reload in the middle of the compaction', () => {
    const state = apply(
      hydrate(initialSessionState('s1'), record('running', { compacting: true })),
      listed(held('u1', 'hello'), held('u2', 'again')),
    );
    expect(state.compacting).toBe(true);
    expect(users(state)).toMatchObject([{ key: 'u1', held: true, mirrored: true }, { key: 'u2' }]);
  });

  it('survives a history re-fetch, also while idle, without being sent again', () => {
    const state = hydrate(sent(), record('idle'), [], true);
    expect(users(state)).toMatchObject([{ key: 'u1', held: true }]);
    expect(state.waiting).toHaveLength(1);
    expect(queuedMessages(state)).toEqual([]);
  });

  it('is shown once when history already holds it', () => {
    const state = hydrate(sent(), record('running'), [row('u1', 'hello')], true);
    expect(users(state)).toHaveLength(1);
    expect(users(state)[0]?.held).toBeUndefined();
  });

  it('is forgotten on a resubscribe until the daemon lists it again', () => {
    expect(users(hydrate(sent(), record('running')))).toEqual([]);
  });
});
