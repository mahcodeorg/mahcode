import { describe, expect, it } from 'vitest';
import type { SystemEvent } from '../api/types';
import { progressText } from '../components/session/overview/context/contextText';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

function apply(state: SessionViewState, event: SystemEvent): SessionViewState {
  return sessionReducer(state, { type: 'event', now: 1000, event });
}

const queued = (waiting: boolean): SystemEvent => ({ type: 'utility_queued', session_id: 's1', waiting });
const loaded: SessionViewState = { ...initialSessionState('s1'), loaded: true };

describe('waiting for a free utility slot', () => {
  it('marks the compaction progress until the call starts', () => {
    let state = apply(loaded, { type: 'compaction_started', session_id: 's1' });
    state = apply(state, queued(true));
    expect(state.summaryProgress?.queued).toBe(true);
    state = apply(state, queued(false));
    expect(state.summaryProgress?.queued).toBe(false);
    state = apply(apply(state, queued(true)), {
      type: 'session_summary_progress',
      session_id: 's1',
      delta: 'hi',
      thinking: false,
    });
    expect(state.summaryProgress).toEqual({ words: 1, writing: true, thinking: false, midWord: true });
  });

  it('never opens or locks a card by itself', () => {
    const state = apply(loaded, queued(true));
    expect([state.compacting, state.summaryProgress]).toEqual([false, null]);
  });

  it('says so in the Bot Context progress', () => {
    const progress = { stage: 'extracting' as const, chunk: 1, chunks: 1, queued: true };
    expect(progressText(progress)).toBe('Extracting facts · Waiting for a free slot');
  });
});
