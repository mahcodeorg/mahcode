import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { deriveActivity } from './activity';
import { hydrateSession } from './hydrate';
import { applyEvent } from './reducer';
import { initialSessionState, type AssistantItem, type SessionViewState } from './state';
import { projectTurns } from './turns';

const S = '22222222-2222-4222-8222-222222222222';
const CHILD = '55555555-5555-4555-8555-555555555555';
const RUN_START = '2026-12-28T13:30:00Z';
const CALL_AT = '2026-12-28T13:30:20Z';
const NOW = Date.parse('2026-12-28T13:32:00Z');

const session = (status: SessionRecord['status'], changedAt = RUN_START): SessionRecord => ({
  id: S, project_id: 'p', parent_session_id: null, agent: 'antigravity', title: null, status,
  created_at: '', updated_at: '', status_changed_at: changedAt,
});

const user = (id: string, at: string): MessageRecord => ({
  id, session_id: S, role: 'user', content: id, thinking: null, token_usage: null, created_at: at,
});

const assistant = (id: string, at = CALL_AT, name = 'run_command', childSessionId?: string): MessageRecord => ({
  id, session_id: S, role: 'assistant', content: '', thinking: null, token_usage: null, created_at: at,
  tool_calls: [{
    id: `call-${id}`, session_id: S, message_id: id, tool_name: name, arguments: { command: 'gh run watch 42' },
    result: null, is_error: false, duration_ms: null, created_at: at, child_session_id: childSessionId,
  }],
});

const tools = (state: SessionViewState) =>
  state.items.filter((i): i is AssistantItem => i.kind === 'assistant').flatMap((i) => i.tools);
const hydrate = (messages: MessageRecord[], record: SessionRecord) =>
  hydrateSession(S, messages, record, initialSessionState(S), NOW);
const events = (state: SessionViewState, list: object[]) =>
  list.reduce<SessionViewState>((s, e) => applyEvent(s, { session_id: S, ...e } as never, NOW), state);

const started = [
  { type: 'session_status_changed', status: 'running' },
  { type: 'tool_started', message_id: 'a1', call_id: 'c1', tool_name: 'run_command', arguments: { command: 'gh run watch 42' } },
];
const steer = (id: string) => ({ type: 'user_message_added', message_id: id, content: id });
const completed = { type: 'tool_completed', message_id: 'a1', call_id: 'c1', is_error: false, output: 'done' };
const turns = (state: SessionViewState) => projectTurns(state.items, { running: state.running, turnStartedAt: state.turnStartedAt, now: NOW });

describe('a running call followed by steered messages, live', () => {
  const live = events(initialSessionState(S), [...started, steer('s1'), steer('s2')]);

  it('stays a running card', () => {
    expect(tools(live)[0]).toMatchObject({ completed: false });
    expect(tools(live)[0]!.interrupted).toBeFalsy();
    // The first steer has no output of its own yet: a turn without a header.
    expect(turns(live).map((t) => t.status)).toEqual(['running', 'completed', 'running']);
  });

  it('is named by the activity line', () => {
    expect(deriveActivity(live, true, NOW + 90_000)).toMatchObject({ kind: 'tool', label: 'Running Run_command' });
  });

  it('survives the next step', () => {
    const state = events(live, [{ type: 'token_delta', message_id: 'a2', delta: 'ok' }]);
    expect(tools(state)[0]).toMatchObject({ completed: false });
  });

  it('finishes normally when its result arrives', () => {
    const state = events(live, [{ type: 'token_delta', message_id: 'a2', delta: 'ok' }, completed]);
    expect(tools(state)[0]).toMatchObject({ completed: true, output: 'done' });
    expect(turns(state)[0]!.status).toBe('completed');
  });

  it.each([
    { type: 'turn_completed' },
    { type: 'session_status_changed', status: 'idle' },
    { type: 'error_occurred', message: 'boom' },
  ])('is closed as interrupted by $type, though it is not the streaming step', (end) => {
    const state = events(live, [{ type: 'token_delta', message_id: 'a2', delta: 'ok' }, end]);
    expect(tools(state)[0]).toMatchObject({ completed: true, interrupted: true });
  });

  it('loses the interrupted label if a result still arrives', () => {
    const state = events(live, [{ type: 'turn_completed' }, completed]);
    expect(tools(state)[0]).toMatchObject({ completed: true, output: 'done' });
    expect(tools(state)[0]!.interrupted).toBeFalsy();
  });
});

describe('a running call, reloaded', () => {
  const history = [user('u1', RUN_START), assistant('a1'), user('s1', '2026-12-28T13:30:57Z')];

  it('stays running with a steered message after it, and finishes', () => {
    const state = hydrate(history, session('running'));
    expect(tools(state)[0]).toMatchObject({ completed: false });
    expect(deriveActivity(state, true, NOW)).toMatchObject({ kind: 'tool' });
    const done = events(state, [{ ...completed, call_id: 'call-a1' }]);
    expect(tools(done)[0]).toMatchObject({ completed: true, output: 'done' });
  });

  it('is closed when the reloaded run then ends', () => {
    const state = events(hydrate(history, session('running')), [{ type: 'session_status_changed', status: 'idle' }]);
    expect(tools(state)[0]).toMatchObject({ completed: true, interrupted: true });
  });

  it('does not revive a call from an earlier run, even as the last message', () => {
    const state = hydrate([assistant('a1')], session('running', '2026-12-28T13:31:00Z'));
    expect(tools(state)[0]).toMatchObject({ completed: true, interrupted: true });
  });

  it('is interrupted once the session is no longer running', () => {
    expect(tools(hydrate(history, session('idle')))[0]).toMatchObject({ interrupted: true });
  });

  it('keeps a foreground subagent card of the current run running', () => {
    const state = hydrate([assistant('a1', CALL_AT, 'Task', CHILD), user('s1', CALL_AT)], session('running'));
    expect(tools(state)[0]).toMatchObject({ completed: false, child: { status: 'running' } });
  });

  it('does not revive a foreground subagent card of an earlier run', () => {
    const state = hydrate([assistant('a1', CALL_AT, 'Task', CHILD)], session('running', '2026-12-28T13:31:00Z'));
    expect(tools(state)[0]).toMatchObject({ completed: true });
  });
});

describe('a background subagent card', () => {
  it('keeps running after the turn that spawned it ends', () => {
    const spawned = JSON.stringify({ status: 'spawned', mode: 'background', child_session_id: CHILD });
    const state = events(initialSessionState(S), [
      { type: 'session_status_changed', status: 'running' },
      { type: 'tool_started', message_id: 'a1', call_id: 'c1', tool_name: 'Task', arguments: {} },
      { type: 'tool_completed', message_id: 'a1', call_id: 'c1', is_error: false, output: spawned },
      { type: 'token_delta', message_id: 'a2', delta: 'ok' },
      { type: 'session_status_changed', status: 'idle' },
    ]);
    expect(tools(state)[0]).toMatchObject({ completed: false });
    expect(tools(state)[0]!.interrupted).toBeFalsy();
  });
});

describe('a spawn result for a child that may already be finished', () => {
  const spawned = JSON.stringify({ status: 'spawned', mode: 'background', child_session_id: CHILD });
  const spawn = [
    { type: 'session_status_changed', status: 'running' },
    { type: 'tool_started', message_id: 'a1', call_id: 'c1', tool_name: 'Task', arguments: {} },
  ];
  const result = { type: 'tool_completed', message_id: 'a1', call_id: 'c1', is_error: false, output: spawned };
  const finished = (success: boolean) => ({ type: 'subagent_completed', parent_session_id: S, child_session_id: CHILD, success });

  it.each([true, false])('closes the card when the child finished first (success: %s)', (success) => {
    const state = events(initialSessionState(S), [...spawn, finished(success), result]);
    expect(tools(state)[0]).toMatchObject({ completed: true, isError: !success, child: { status: success ? 'completed' : 'failed' } });
  });

  it('runs until the child finishes afterwards', () => {
    const open = events(initialSessionState(S), [...spawn, result]);
    expect(tools(open)[0]).toMatchObject({ completed: false });
    expect(tools(events(open, [finished(true)]))[0]).toMatchObject({ completed: true, isError: false });
  });

  it('stays closed when the result is replayed on top of hydrated history', () => {
    const record = assistant('a1', CALL_AT, 'Task');
    record.tool_calls![0] = { ...record.tool_calls![0]!, id: 'c1', result: spawned, child_status: 'completed' };
    const state = events(hydrate([record], session('running')), [result]);
    expect(tools(state)[0]).toMatchObject({ completed: true, child: { status: 'completed' } });
  });
});
