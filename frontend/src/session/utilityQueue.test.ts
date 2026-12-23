import { describe, expect, it } from 'vitest';
import type { SystemEvent } from '../api/types';
import { progressText } from '../components/session/overview/context/contextText';
import { applyContextJob } from './compactionSteps';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

function apply(state: SessionViewState, event: SystemEvent): SessionViewState {
  return sessionReducer(state, { type: 'event', now: 1000, event });
}

const queued = (waiting: boolean): SystemEvent => ({ type: 'utility_queued', session_id: 's1', waiting });
const loaded: SessionViewState = { ...initialSessionState('s1'), loaded: true };

describe('waiting for a free utility slot', () => {
  it('marks the compaction preview until the call starts', () => {
    let state = apply(loaded, { type: 'compaction_started', session_id: 's1' });
    state = apply(state, queued(true));
    expect(state.summaryPreview?.queued).toBe(true);
    state = apply(state, queued(false));
    expect(state.summaryPreview?.queued).toBe(false);
    state = apply(apply(state, queued(true)), {
      type: 'session_summary_progress',
      session_id: 's1',
      delta: 'hi',
      thinking: false,
    });
    expect(state.summaryPreview).toEqual({ text: 'hi', thinking: '' });
  });

  it('never opens or locks a card by itself', () => {
    const state = apply(loaded, queued(true));
    expect([state.compacting, state.summaryPreview]).toEqual([false, null]);
  });

  it('says so on the Bot Context step', () => {
    const steps = applyContextJob(null, {
      type: 'bot_context_progress',
      session_id: 's1',
      bot_id: 'b1',
      trigger: 'compaction',
      holds_chat: true,
      stage: 'extracting',
      chunk: 1,
      chunks: 1,
      queued: true,
    });
    expect(progressText(steps.context)).toBe('Extracting facts · Waiting for a free slot');
  });
});
