import { describe, expect, it } from 'vitest';
import type { MessageRecord, TokenUsage } from '../api/types';
import { contextTokensOf, resolveContextWindow } from './contextTokens';
import { hydrateSession } from './hydrate';
import { sessionReducer } from './reducer';
import { initialSessionState } from './state';

const S = '33333333-3333-4333-8333-333333333333';

const usage = (extra: Partial<TokenUsage> = {}): TokenUsage => ({
  input_tokens: 8,
  output_tokens: 2333,
  reasoning_tokens: 0,
  cache_read_tokens: 753149,
  cache_write_tokens: 3952,
  ...extra,
});

const assistant = (id: string, token_usage: TokenUsage): MessageRecord => ({
  id,
  session_id: S,
  role: 'assistant',
  content: 'ok',
  thinking: null,
  token_usage,
  created_at: '2026-12-02T10:00:00Z',
  tool_calls: [],
});

describe('contextTokensOf', () => {
  it('prefers the stamped per-call context size', () => {
    expect(contextTokensOf(usage({ context_tokens: 150_000 }))).toBe(150_000);
  });
  it('falls back to input_tokens for native single-call records', () => {
    expect(contextTokensOf(usage({ input_tokens: 42_000, cache_read_tokens: 0, cache_write_tokens: 0 }))).toBe(42_000);
    expect(contextTokensOf(usage({ context_tokens: null, input_tokens: 5 }))).toBe(5);
  });
});

describe('session meter', () => {
  it('step_progress uses the stamped context size', () => {
    const state = sessionReducer(initialSessionState(S), {
      type: 'event',
      event: { type: 'step_progress', session_id: S, step_index: 0, token_usage: usage({ context_tokens: 90_000 }), duration_ms: 1 },
      now: 1,
    });
    expect(state.lastInputTokens).toBe(90_000);
  });

  it('hydrate takes the newest assistant message context size', () => {
    const session = { id: S, project_id: 'p', parent_session_id: null, agent: 'coder', title: null, status: 'idle', created_at: '', updated_at: '' } as const;
    const state = hydrateSession(
      S,
      [assistant('a1', usage({ context_tokens: 10_000 })), assistant('a2', usage({ context_tokens: 150_000 }))],
      session,
      initialSessionState(S),
      0,
    );
    expect(state.lastInputTokens).toBe(150_000);
  });

  it('hydrate resets lastInputTokens at bot checkpoint dividers without polluting usage', () => {
    const session = { id: S, project_id: 'p', parent_session_id: null, agent: 'coder', title: null, status: 'idle', created_at: '', updated_at: '' } as const;
    const legacyDivider: MessageRecord = {
      id: 'd1',
      session_id: S,
      role: 'system',
      content: '[mahcode:bot-checkpoint] Context compacted\n\nSummary',
      thinking: null,
      token_usage: null,
      created_at: '2026-12-02T10:01:00Z',
      tool_calls: [],
    };
    const afterLegacy = hydrateSession(
      S,
      [assistant('a1', usage({ context_tokens: 260_000 })), legacyDivider],
      session,
      initialSessionState(S),
      0,
    );
    expect(afterLegacy.lastInputTokens).toBe(0);

    const stampedDivider: MessageRecord = {
      ...legacyDivider,
      id: 'd2',
      token_usage: usage({ input_tokens: 18_500, context_tokens: 18_500 }),
    };
    const afterStamped = hydrateSession(
      S,
      [assistant('a1', usage({ context_tokens: 260_000 })), stampedDivider],
      session,
      initialSessionState(S),
      0,
    );
    expect(afterStamped.lastInputTokens).toBe(18_500);
    expect(afterStamped.usage.input_tokens).toBe(8);

    const afterNextTurn = hydrateSession(
      S,
      [assistant('a1', usage({ context_tokens: 260_000 })), stampedDivider, assistant('a2', usage({ context_tokens: 42_000 }))],
      session,
      initialSessionState(S),
      0,
    );
    expect(afterNextTurn.lastInputTokens).toBe(42_000);
  });
});

describe('resolveContextWindow', () => {
  it('prefers the reported window, then the catalog, else null', () => {
    expect(resolveContextWindow(1_000_000, 200_000)).toBe(1_000_000);
    expect(resolveContextWindow(null, 200_000)).toBe(200_000);
    expect(resolveContextWindow(0, undefined)).toBeNull();
  });
});
