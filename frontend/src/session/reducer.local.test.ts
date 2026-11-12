import { describe, expect, it } from 'vitest';
import { sessionReducer } from './reducer';
import { initialSessionState } from './state';

describe('slash-command local actions', () => {
  it('pushes local notices with deterministic keys', () => {
    const state = sessionReducer(initialSessionState('s'), { type: 'local_notice', text: 'Usage: /watchdog on|off' });
    expect(state.items).toEqual([{ kind: 'notice', key: 'notice-0', tone: 'info', text: 'Usage: /watchdog on|off' }]);
    const err = sessionReducer(state, { type: 'local_notice', text: 'boom', tone: 'error' });
    expect(err.items[1]).toMatchObject({ tone: 'error', key: 'notice-1' });
  });

  it('clears the visible transcript', () => {
    let state = sessionReducer(initialSessionState('s'), { type: 'local_send', messageId: 'm', text: 'hi', now: 1 });
    state = sessionReducer(state, { type: 'local_clear' });
    expect(state.items).toEqual([]);
    expect(state.pendingIndex).toBeNull();
  });

  it('marks the session running when compaction is requested', () => {
    const state = sessionReducer(initialSessionState('s'), { type: 'local_compact', now: 42 });
    expect(state.running).toBe(true);
    expect(state.turnStartedAt).toBe(42);
  });
});
