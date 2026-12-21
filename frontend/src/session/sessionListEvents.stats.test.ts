import { describe, expect, it } from 'vitest';
import type { SessionRecord, SystemEvent } from '../api/types';
import { applySessionListEvent } from './sessionListEvents';

const base = { id: 's1', project_id: 'p', title: 't', status: 'idle' } as SessionRecord;
const NOW = '2026-12-21T12:00:00.000Z';

describe('session list stats events', () => {
  it('bumps last_message_at on a user message and turn completion', () => {
    const user = { type: 'user_message_added', session_id: 's1', message_id: 'm', content: 'hi' } as SystemEvent;
    expect(applySessionListEvent([base], user, NOW).sessions[0]?.last_message_at).toBe(NOW);
    const done = { type: 'turn_completed', session_id: 's1', duration_ms: 1 } as SystemEvent;
    expect(applySessionListEvent([base], done, NOW).sessions[0]?.last_message_at).toBe(NOW);
  });

  it('updates context_tokens from step usage, ignoring zero', () => {
    const usage = (input: number) =>
      ({ type: 'step_progress', session_id: 's1', step_index: 0, duration_ms: 1, token_usage: { input_tokens: input } }) as SystemEvent;
    expect(applySessionListEvent([base], usage(5000), NOW).sessions[0]?.context_tokens).toBe(5000);
    const kept = applySessionListEvent([{ ...base, context_tokens: 9 }], usage(0), NOW).sessions[0];
    expect(kept?.context_tokens).toBe(9);
    const stamped = { type: 'step_progress', session_id: 's1', step_index: 0, duration_ms: 1, token_usage: { input_tokens: 8, context_tokens: 757_000 } } as SystemEvent;
    expect(applySessionListEvent([base], stamped, NOW).sessions[0]?.context_tokens).toBe(757_000);
  });

  it('never asks for a refetch for an unknown session', () => {
    const ev = { type: 'turn_completed', session_id: 'nope', duration_ms: 1 } as SystemEvent;
    expect(applySessionListEvent([base], ev, NOW).refresh).toBe(false);
  });
});
