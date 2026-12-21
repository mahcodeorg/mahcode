import { describe, expect, it } from 'vitest';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

describe('older-history load failure', () => {
  it('an empty final page stops further auto-loading, and an error notice is surfaced', () => {
    let state: SessionViewState = { ...initialSessionState('s1'), hasMoreHistory: true, oldestMessageId: 'm1' };
    state = sessionReducer(state, { type: 'prepend_history', messages: [], hasMore: false, now: 1 });
    state = sessionReducer(state, { type: 'local_notice', text: 'Could not load earlier messages: boom', tone: 'error' });
    expect(state.hasMoreHistory).toBe(false);
    expect(state.items.at(-1)).toMatchObject({ kind: 'notice', tone: 'error' });
  });
});
