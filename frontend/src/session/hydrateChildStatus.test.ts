import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { hydrateSession } from './hydrate';
import { initialSessionState, type AssistantItem, type ChildStatus } from './state';

const S = '11111111-1111-4111-8111-111111111111';
const CHILD = 'b10fff4b-6432-4f89-8d2a-95a74d43b986';

const session: SessionRecord = {
  id: S,
  project_id: 'p',
  parent_session_id: null,
  agent: 'antigravity',
  title: null,
  status: 'idle',
  created_at: '',
  updated_at: '',
};

function invokeSubagent(childStatus?: 'running' | 'completed' | 'failed' | 'idle'): MessageRecord[] {
  const created_at = '2026-11-16T10:00:00Z';
  return [
    {
      id: 'm1',
      session_id: S,
      role: 'assistant',
      content: 'Dispatched.',
      thinking: null,
      token_usage: null,
      created_at,
      tool_calls: [
        {
          id: 'agy-f81bedb5-6',
          session_id: S,
          message_id: 'm1',
          tool_name: 'invoke_subagent',
          arguments: { Role: 'Echo tester', TypeName: 'general', Prompt: 'Reply BANANA' },
          result: JSON.stringify({ status: 'spawned', mode: 'background', child_session_id: CHILD, conversationId: CHILD }),
          is_error: false,
          duration_ms: 70,
          created_at,
          child_session_id: CHILD,
          ...(childStatus ? { child_status: childStatus } : {}),
        },
      ],
    },
  ];
}

function hydrate(messages: MessageRecord[], previousStatus?: ChildStatus) {
  const previous = initialSessionState(S);
  if (previousStatus) previous.subagents[CHILD] = { sessionId: CHILD, status: previousStatus };
  const state = hydrateSession(S, messages, session, previous, 0);
  const card = (state.items[0] as AssistantItem).tools[0]!;
  return { state, card };
}

describe('hydrating engine subagent cards with persisted child status', () => {
  it('shows a running child with a live card and its role', () => {
    const { state, card } = hydrate(invokeSubagent('running'));
    expect(state.subagents[CHILD]).toMatchObject({ status: 'running', agent: 'Echo tester' });
    expect(card.completed).toBe(false);
  });

  it('maps completed/idle/failed records to terminal statuses', () => {
    expect(hydrate(invokeSubagent('completed')).state.subagents[CHILD]!.status).toBe('completed');
    expect(hydrate(invokeSubagent('idle')).state.subagents[CHILD]!.status).toBe('completed');
    const failed = hydrate(invokeSubagent('failed'));
    expect(failed.state.subagents[CHILD]!.status).toBe('failed');
    expect(failed.card.isError).toBe(true);
  });

  it('lets a terminal record override a stale live running status', () => {
    expect(hydrate(invokeSubagent('completed'), 'running').state.subagents[CHILD]!.status).toBe('completed');
  });

  it('keeps live state when the record is still running or absent', () => {
    expect(hydrate(invokeSubagent('running'), 'completed').state.subagents[CHILD]!.status).toBe('completed');
    expect(hydrate(invokeSubagent(), 'running').state.subagents[CHILD]!.status).toBe('running');
    expect(hydrate(invokeSubagent()).state.subagents[CHILD]!.status).toBe('unknown');
  });
});
