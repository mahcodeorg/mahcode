import { describe, expect, it } from 'vitest';
import type { MessageRecord, SystemEvent } from '../api/types';
import { stepsLinger } from './compactionSteps';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

const ids = { session_id: 's1', bot_id: 'b1' };
const compaction: SystemEvent = { type: 'compaction_started', session_id: 's1' };
const completed: SystemEvent = {
  type: 'compaction_completed',
  session_id: 's1',
  tokens_before: 100,
  tokens_after: 10,
  original_message_count: 9,
  compacted_message_count: 2,
  summary: 'sum',
};
const started = (trigger: 'compaction' | 'hourly' | 'manual' = 'compaction'): SystemEvent => ({
  type: 'bot_context_update_started',
  trigger,
  ...ids,
});
const progress: SystemEvent = { type: 'bot_context_progress', stage: 'extracting', chunk: 2, chunks: 5, ...ids };
const finished = (ok = true): SystemEvent => ({
  type: 'bot_context_update_finished',
  ok,
  added: 1,
  updated: 0,
  archived: 0,
  version: 2,
  error: ok ? null : 'boom',
  ...ids,
});

const loaded = (): SessionViewState => ({ ...initialSessionState('s1'), loaded: true });
const run = (events: SystemEvent[], state = loaded()) =>
  events.reduce((s, event) => sessionReducer(s, { type: 'event', event, now: 1000 }), state);
const status = (state: SessionViewState, updating: boolean, lastError: string | null = null) =>
  sessionReducer(state, {
    type: 'context_status',
    updating,
    lastError,
    seen: state.compactionSteps?.context ?? null,
  });

describe('compaction steps', () => {
  it('tracks the context step with its stage and part', () => {
    const state = run([compaction, started(), progress]);
    expect(state.compactionSteps).toMatchObject({
      summary: 'running',
      context: { status: 'running', stage: 'extracting', chunk: 2, chunks: 5 },
    });
  });

  it('handles the context finishing first', () => {
    let state = run([compaction, started(), finished()]);
    expect(state.compacting).toBe(true);
    expect(state.compactionSteps?.context?.status).toBe('done');
    state = run([completed], state);
    expect(state.compacting).toBe(false);
    expect(stepsLinger(state.compactionSteps)).toBe(false);
  });

  it('handles the summary finishing first, without keeping the chat locked', () => {
    let state = run([compaction, started(), completed]);
    expect(state.compacting).toBe(false);
    expect(state.compactionSteps?.summary).toBe('done');
    expect(stepsLinger(state.compactionSteps)).toBe(true);
    state = run([finished()], state);
    expect(stepsLinger(state.compactionSteps)).toBe(false);
  });

  it('keeps a failed context step visible until dismissed', () => {
    const state = run([compaction, started(), finished(false), completed]);
    expect(stepsLinger(state.compactionSteps)).toBe(true);
    expect(sessionReducer(state, { type: 'dismiss_compaction_steps' }).compactionSteps).toBeNull();
  });

  it('accepts the context start on either side of the compaction events', () => {
    expect(run([started(), compaction]).compactionSteps?.context?.status).toBe('running');
    const late = run([compaction, completed, started()]);
    expect(late.compacting).toBe(false);
    expect(late.compactionSteps).toMatchObject({ summary: 'done', context: { status: 'running' } });
  });

  it('adopts a context job whose start was missed while compacting', () => {
    expect(run([compaction, progress]).compactionSteps?.context?.status).toBe('running');
  });

  it.each(['hourly', 'manual'] as const)('a %s update shows no card and never marks the session busy', (trigger) => {
    const idle = loaded();
    const state = run([started(trigger), progress, finished()], idle);
    expect(state).toBe(idle);
  });

  it('does not take an hourly job for the compaction step', () => {
    const state = run([compaction, started('hourly'), progress, finished()]);
    expect(state.compactionSteps?.context).toBeNull();
  });

  it('ignores another session', () => {
    const other = { ...started(), session_id: 's2' } as SystemEvent;
    const state = run([compaction]);
    expect(run([other], state)).toBe(state);
  });

  it('settles a step whose finish was missed from `updating`', () => {
    const state = run([compaction, started(), completed]);
    expect(status(state, true).compactionSteps?.context?.status).toBe('running');
    expect(status(state, false).compactionSteps?.context?.status).toBe('done');
    expect(status(state, false, 'boom').compactionSteps?.context?.status).toBe('failed');
  });

  it('ignores an answer that predates the latest event', () => {
    const before = run([compaction]);
    const state = run([started()], before);
    const stale = sessionReducer(state, { type: 'context_status', updating: false, lastError: null, seen: null });
    expect(stale).toBe(state);
  });

  it('does not invent an outcome for a job that was never seen', () => {
    const state = status(run([compaction]), false);
    expect(state.compactionSteps?.context).toBeNull();
    expect(status(run([compaction]), true).compactionSteps?.context?.status).toBe('running');
  });

  it('marks the summary failed on an error, and drops the card on a plain stop', () => {
    const failed = run([compaction, started(), { type: 'error_occurred', session_id: 's1', message: 'no model' }]);
    expect(failed.compactionSteps?.summary).toBe('failed');
    const stopped = run([compaction, started(), { type: 'session_status_changed', session_id: 's1', status: 'idle' }]);
    expect(stopped.compactionSteps).toBeNull();
  });

  describe('across a re-fetch', () => {
    const session = { id: 's1', status: 'running' } as never;
    const hydrate = (state: SessionViewState, messages: MessageRecord[] = [], record = session) =>
      sessionReducer(state, { type: 'hydrate', messages, session: record, now: 2000 });

    it('keeps the step state while still compacting', () => {
      const state = hydrate(run([compaction, started(), progress]));
      expect(state.compacting).toBe(true);
      expect(state.compactionSteps?.context?.stage).toBe('extracting');
    });

    it('marks the summary done when history shows the checkpoint, keeping the context step', () => {
      const marker = {
        id: 'm1',
        role: 'system',
        content: '[mahcode:bot-checkpoint] x',
        created_at: '2026-12-23T10:00:00Z',
      } as MessageRecord;
      const before = run([compaction, started()]);
      const state = hydrate(before, [marker]);
      expect(state.compacting).toBe(false);
      expect(state.compactionSteps).toMatchObject({ summary: 'done', context: { status: 'running' } });
    });

    it('keeps a context step that outlived the compaction', () => {
      const state = hydrate(run([compaction, started(), completed]), [], { id: 's1', status: 'idle' } as never);
      expect(state.compactionSteps?.context?.status).toBe('running');
    });
  });
});
