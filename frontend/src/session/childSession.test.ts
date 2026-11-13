import { describe, expect, it } from 'vitest';
import type { MessageRecord, ServerMessage, SessionRecord, SystemEvent } from '../api/types';
import { ChildEventLog } from './childEventLog';
import { hydrateSession } from './hydrate';
import { sessionReducer } from './reducer';
import { initialSessionState } from './state';
import { childStatus, shouldReplayLog } from './useChildSession';

const P = '11111111-1111-4111-8111-111111111111';
const C = '33333333-3333-4333-8333-333333333333';
const G = '44444444-4444-4444-8444-444444444444';
const M = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';

const ev = (event: SystemEvent): ServerMessage => ({ kind: 'event', ...event }) as ServerMessage;

function session(over: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id: C,
    project_id: 'p',
    parent_session_id: P,
    agent: 'reviewer',
    title: 'Diff Reviewer',
    status: 'running',
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...over,
  };
}

function message(role: MessageRecord['role'], over: Partial<MessageRecord> = {}): MessageRecord {
  return { id: `${role}-1`, session_id: C, role, content: 'x', thinking: null, token_usage: null, created_at: '2026-01-01T00:00:00Z', ...over };
}

describe('ChildEventLog', () => {
  it('records descendant events only, per child, with a cap', () => {
    const log = new ChildEventLog(P, 2);
    log.record(ev({ type: 'token_delta', session_id: P, message_id: M, delta: 'root' }));
    log.record(ev({ type: 'token_delta', session_id: C, message_id: M, delta: 'a' }));
    log.record(ev({ type: 'token_delta', session_id: C, message_id: M, delta: 'b' }));
    log.record(ev({ type: 'token_delta', session_id: C, message_id: M, delta: 'c' }));
    log.record(ev({ type: 'subagent_spawned', parent_session_id: C, child_session_id: G, call_id: 'x', agent: 'helper' }));
    log.record({ kind: 'pong' });
    expect(log.eventsFor(P)).toEqual([]);
    expect(log.eventsFor(C).map((e) => (e.type === 'token_delta' ? e.delta : e.type))).toEqual(['c', 'subagent_spawned']);
  });

  it('replaying recorded events rebuilds a running child transcript', () => {
    const log = new ChildEventLog(P);
    log.record(ev({ type: 'thinking_delta', session_id: C, message_id: M, delta: 'plan' }));
    log.record(ev({ type: 'token_delta', session_id: C, message_id: M, delta: 'Working on it' }));
    log.record(ev({ type: 'tool_started', session_id: C, message_id: M, call_id: 't1', tool_name: 'read', arguments: { path: 'a' } }));
    let state = sessionReducer(initialSessionState(C), {
      type: 'hydrate',
      messages: [message('user', { content: 'Review the diff' })],
      session: session(),
      now: 0,
    });
    for (const event of log.eventsFor(C)) state = sessionReducer(state, { type: 'event', event, now: 1 });
    expect(state.parentSessionId).toBe(P);
    expect(state.items.map((i) => i.kind)).toEqual(['user', 'assistant']);
    const assistant = state.items[1];
    expect(assistant?.kind === 'assistant' && assistant.tools[0]?.name).toBe('read');
  });
});

describe('child session status and replay', () => {
  it('replays the log only while history is just the task prompt', () => {
    expect(shouldReplayLog([message('user')], session())).toBe(true);
    expect(shouldReplayLog([message('user'), message('assistant')], session())).toBe(false);
    expect(shouldReplayLog([message('user')], session({ status: 'completed' }))).toBe(false);
  });

  it('maps record status, live completion and fallbacks', () => {
    expect(childStatus(session(), null, undefined)).toBe('running');
    expect(childStatus(session({ status: 'faulted' }), null, undefined)).toBe('failed');
    expect(childStatus(session(), { success: true }, undefined)).toBe('completed');
    expect(childStatus(null, null, 'running')).toBe('running');
    expect(childStatus(null, null, undefined)).toBe('unknown');
  });
});

describe('foreground child links in history', () => {
  it('links a foreground subagent call to the daemon-provided child session id', () => {
    const state = hydrateSession(
      P,
      [
        message('assistant', {
          session_id: P,
          tool_calls: [
            {
              id: 'c1',
              session_id: P,
              message_id: null,
              tool_name: 'subagent',
              arguments: { name: 'reviewer', display_name: 'Diff Reviewer', prompt: 'Review' },
              result: 'All good',
              is_error: false,
              duration_ms: 42_000,
              created_at: '2026-01-01T00:00:00Z',
              child_session_id: C,
            },
          ],
        }),
      ],
      session({ id: P, parent_session_id: null }),
      initialSessionState(P),
    );
    const item = state.items[0];
    const card = item?.kind === 'assistant' ? item.tools[0] : undefined;
    expect(card?.child).toMatchObject({ sessionId: C, agent: 'Diff Reviewer', status: 'completed', durationMs: 42_000 });
    expect(state.parentSessionId).toBeNull();
  });

  it('records live spawn and completion times', () => {
    let state = initialSessionState(P);
    state = sessionReducer(state, { type: 'event', now: 10, event: { type: 'tool_started', session_id: P, message_id: M, call_id: 'c1', tool_name: 'subagent' } });
    state = sessionReducer(state, {
      type: 'event',
      now: 20,
      event: { type: 'subagent_spawned', parent_session_id: P, child_session_id: C, call_id: 'c1', agent: 'Diff Reviewer' },
    });
    state = sessionReducer(state, {
      type: 'event',
      now: 5_020,
      event: { type: 'subagent_completed', parent_session_id: P, child_session_id: C, success: true },
    });
    expect(state.subagents[C]).toMatchObject({ startedAt: 20, endedAt: 5_020, status: 'completed' });
  });
});
