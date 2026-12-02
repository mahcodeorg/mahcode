import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { hydrateSession } from './hydrate';
import { sessionReducer } from './reducer';
import { initialSessionState, type AssistantItem, type SessionViewState } from './state';

const S = '22222222-2222-4222-8222-222222222222';
const LIVE = 'live-msg';

function record(status: SessionRecord['status']): SessionRecord {
  return {
    id: S,
    project_id: 'p',
    parent_session_id: null,
    agent: 'antigravity',
    title: null,
    status,
    created_at: '',
    updated_at: '',
  };
}

const userMessage: MessageRecord = {
  id: 'u1',
  session_id: S,
  role: 'user',
  content: 'Why is the sky blue?',
  thinking: null,
  token_usage: null,
  created_at: '2026-12-02T10:00:00Z',
  tool_calls: [],
};

function streamed(text: string): SessionViewState {
  let state = hydrateSession(S, [userMessage], record('running'), initialSessionState(S), 0);
  for (const delta of text.split(' ')) {
    state = sessionReducer(state, {
      type: 'event',
      event: { type: 'token_delta', session_id: S, message_id: LIVE, delta: `${delta} ` },
      now: 1,
    });
  }
  return state;
}

function lastAssistant(state: SessionViewState): AssistantItem {
  const items = state.items.filter((item): item is AssistantItem => item.kind === 'assistant');
  return items[items.length - 1]!;
}

describe('re-hydrating while a step is streaming', () => {
  it('keeps the streamed prefix and appends later deltas to it', () => {
    const before = streamed('Sunlight scatters off air molecules.');
    const rehydrated = hydrateSession(S, [userMessage], record('running'), before, 2);
    const after = sessionReducer(rehydrated, {
      type: 'event',
      event: { type: 'token_delta', session_id: S, message_id: LIVE, delta: 'Blue scatters most.' },
      now: 3,
    });

    const assistants = after.items.filter((item) => item.kind === 'assistant');
    expect(assistants).toHaveLength(1);
    expect(lastAssistant(after).content).toBe('Sunlight scatters off air molecules. Blue scatters most.');
    expect(lastAssistant(after).streaming).toBe(true);
  });

  it('uses the persisted message once the daemon has stored it', () => {
    const before = streamed('Partial text');
    const persisted: MessageRecord = { ...userMessage, id: LIVE, role: 'assistant', content: 'Full final text.' };
    const state = hydrateSession(S, [userMessage, persisted], record('running'), before, 2);

    expect(state.items.filter((item) => item.kind === 'assistant')).toHaveLength(1);
    expect(lastAssistant(state).content).toBe('Full final text.');
    expect(state.pendingIndex).toBeNull();
  });

  it('drops the streaming step when the session is no longer running', () => {
    const before = streamed('Partial text');
    const state = hydrateSession(S, [userMessage], record('idle'), before, 2);

    expect(state.items.some((item) => item.kind === 'assistant')).toBe(false);
    expect(state.pendingIndex).toBeNull();
  });
});
