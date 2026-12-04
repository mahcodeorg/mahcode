import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { hydrateSession } from './hydrate';
import { initialSessionState, type AssistantItem, type SessionViewState } from './state';

const S = '22222222-2222-4222-8222-222222222222';
const M1 = '11111111-1111-4111-8111-111111111111';

function record(status: SessionRecord['status']): SessionRecord {
  return {
    id: S,
    project_id: 'p',
    parent_session_id: null,
    agent: 'claude_code',
    title: null,
    status,
    created_at: '',
    updated_at: '',
  };
}

/** One assistant step holding a call that reported and one that never did. */
const assistant = (status: SessionRecord['status']): MessageRecord => ({
  id: M1,
  session_id: S,
  role: 'assistant',
  content: '',
  thinking: null,
  token_usage: null,
  created_at: '2026-12-04T11:37:10Z',
  tool_calls: [
    {
      id: 'answered',
      session_id: S,
      message_id: M1,
      tool_name: 'read',
      arguments: { path: 'a.rs' },
      result: 'fn main',
      is_error: false,
      duration_ms: 12,
      created_at: '2026-12-04T11:37:10Z',
    },
    {
      // A call abandoned by its turn: no result row was ever written.
      id: 'abandoned',
      session_id: S,
      message_id: M1,
      tool_name: 'mcp__local-mahcode__wait_for_session',
      arguments: { session_id: 'abc', timeout_seconds: 280 },
      result: null,
      is_error: false,
      duration_ms: null,
      created_at: '2026-12-04T11:37:11Z',
    },
  ],
});

function hydrate(status: SessionRecord['status']): SessionViewState {
  return hydrateSession(S, [assistant(status)], record(status), initialSessionState(S), 0);
}

const tools = (state: SessionViewState) => (state.items.find((i): i is AssistantItem => i.kind === 'assistant')!).tools;

describe('hydrating abandoned tool calls', () => {
  it('closes a call that never reported a result and marks it interrupted', () => {
    const [answered, abandoned] = tools(hydrate('running'));
    expect(answered).toMatchObject({ completed: true, isError: false });
    expect(answered!.interrupted).toBeFalsy();
    // Must not spin forever, and must not be shown as a success.
    expect(abandoned).toMatchObject({ completed: true, interrupted: true, isError: false, output: null });
  });

  it('does not mark a call interrupted when it reported an empty result', () => {
    const message = assistant('idle');
    message.tool_calls![1]!.result = '';
    const state = hydrateSession(S, [message], record('idle'), initialSessionState(S), 0);
    const [, abandoned] = tools(state);
    expect(abandoned!.interrupted).toBeFalsy();
  });

  it('does not mark a failed call interrupted', () => {
    const message = assistant('idle');
    message.tool_calls![1]!.is_error = true;
    const state = hydrateSession(S, [message], record('idle'), initialSessionState(S), 0);
    const [, failed] = tools(state);
    expect(failed).toMatchObject({ completed: true, isError: true });
    expect(failed!.interrupted).toBeFalsy();
  });
});
