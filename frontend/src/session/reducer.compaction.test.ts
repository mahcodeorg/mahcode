import { describe, expect, it } from 'vitest';
import type { SessionRecord, SystemEvent } from '../api/types';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

function apply(state: SessionViewState, event: SystemEvent, now = 1000): SessionViewState {
  return sessionReducer(state, { type: 'event', now, event });
}

const progress = (delta: string, thinking = false): SystemEvent => ({
  type: 'session_summary_progress',
  session_id: 's1',
  delta,
  thinking,
});

const started: SystemEvent = { type: 'compaction_started', session_id: 's1' };

const loaded = (): SessionViewState => ({ ...initialSessionState('s1'), loaded: true });

describe('sessionReducer compaction progress', () => {
  it('resets the progress and records the start time', () => {
    const state = apply({ ...loaded(), summaryProgress: { words: 9, writing: true, thinking: true } }, started, 500);
    expect(state.summaryProgress).toEqual({ words: 0, writing: false, thinking: false });
    expect(state.compactingSince).toBe(500);
  });

  it('tracks the stage and counts words while compacting', () => {
    let state = apply(loaded(), started, 500);
    state = apply(state, progress('hm ', true));
    state = apply(state, progress('## Check'));
    state = apply(state, progress('point'));
    expect(state.summaryProgress).toMatchObject({ words: 2, writing: true, thinking: true });
    expect(state.compactingSince).toBe(500);
  });

  const endings: [string, SystemEvent][] = [
    [
      'completion',
      {
        type: 'compaction_completed',
        session_id: 's1',
        original_message_count: 4,
        compacted_message_count: 2,
        tokens_before: 100,
        tokens_after: 10,
      },
    ],
    ['failure', { type: 'error_occurred', session_id: 's1', message: 'boom' }],
    ['cancel or idle', { type: 'session_status_changed', session_id: 's1', status: 'idle' }],
    ['turn end', { type: 'turn_completed', session_id: 's1', duration_ms: 1 }],
  ];

  it.each(endings)('clears the progress on %s', (_name, ending) => {
    let state = apply(loaded(), started);
    state = apply(state, progress('text'));
    state = apply(state, ending);
    expect(state.compacting).toBe(false);
    expect(state.compactingSince).toBeNull();
    expect(state.summaryProgress).toBeNull();
  });

  it('unlocks when the turn resumes, as after a failed automatic compaction', () => {
    let state = apply({ ...loaded(), running: true }, started);
    state = apply(state, { type: 'token_delta', session_id: 's1', message_id: 'm1', delta: 'answer' });
    expect(state).toMatchObject({ compacting: false, compactingSince: null, summaryProgress: null });
  });

  it('shows the card to a running view that missed the start', () => {
    const state = apply({ ...loaded(), running: true }, progress('tail'), 700);
    expect(state.compacting).toBe(true);
    expect(state.compactingSince).toBe(700);
    expect(state.summaryProgress).toMatchObject({ words: 1, writing: true });
  });

  const record = (extra: Partial<SessionRecord>): SessionRecord => ({
    id: 's1',
    project_id: 'p1',
    parent_session_id: null,
    agent: 'Code',
    title: 'Test',
    status: 'idle',
    created_at: '2026-12-23T00:00:00Z',
    updated_at: '2026-12-23T00:00:00Z',
    ...extra,
  });

  const join = (extra: Partial<SessionRecord>): SessionViewState =>
    sessionReducer(initialSessionState('s1'), { type: 'hydrate', messages: [], session: record(extra), now: 100 });

  const handoffFinished = (error: string | null): SystemEvent => ({
    type: 'session_handoff_finished',
    session_id: 's1',
    new_session_id: error ? null : 's2',
    error,
  });

  it.each([
    ['finishes', null],
    ['fails', 'provider exploded'],
  ])('stays unlocked when a view joins mid-handoff and it %s', (_name, error) => {
    let state = join({ handoff: { model: 'm', override_current: false } });
    state = apply(state, progress('doc'));
    expect(state.compacting).toBe(false);
    state = apply(state, handoffFinished(error));
    expect(state.compacting).toBe(false);
    expect(state.summaryProgress).toBeNull();
  });

  it('does not infer a compaction in an idle session', () => {
    const state = apply(join({}), progress('doc'));
    expect(state.compacting).toBe(false);
  });

  it.each([
    ['handoff', handoffFinished(null)],
    ['failed handoff', handoffFinished('boom')],
    [
      'migration',
      {
        type: 'session_migration_finished',
        session_id: 's1',
        headline: 'h',
        carried: 0,
        omitted: 0,
        method: 'direct',
      } satisfies SystemEvent,
    ],
  ])('ends an inferred compaction when an unannounced %s finishes', (_name, finished) => {
    let state = apply(join({ status: 'running' }), progress('doc'));
    expect(state.compacting).toBe(true);
    state = apply(state, finished);
    expect(state.compacting).toBe(false);
    expect(state.compactingSince).toBeNull();
    expect(state.summaryProgress).toBeNull();
  });

  it('unlocks on idle when a delta arrives after the end event', () => {
    let state = apply(join({ status: 'running' }), handoffFinished(null));
    state = apply(state, progress('late'));
    state = apply(state, { type: 'session_status_changed', session_id: 's1', status: 'idle' });
    expect(state.compacting).toBe(false);
    state = apply(state, progress('later still'));
    expect(state.compacting).toBe(false);
  });

  it('does not treat handoff progress as compaction', () => {
    let state: SessionViewState = { ...loaded(), handoff: { model: 'm', override_current: false } };
    state = apply(state, progress('doc'));
    state = apply(state, { type: 'turn_completed', session_id: 's1', duration_ms: 1 });
    expect(state.compacting).toBe(false);
    expect(state.summaryProgress).toMatchObject({ words: 1, writing: true });
  });

  it('shows an info notice for zero-compacted compaction_completed instead of 0 → 0 tokens', () => {
    const state = apply(loaded(), {
      type: 'compaction_completed',
      session_id: 's1',
      original_message_count: 2,
      compacted_message_count: 0,
      tokens_before: 0,
      tokens_after: 0,
    });
    const last = state.items[state.items.length - 1];
    expect(last).toMatchObject({
      kind: 'notice',
      tone: 'info',
      text: 'No older conversation history to compact yet (recent turns are kept verbatim).',
    });
  });
});

describe('sessionReducer utility retry', () => {
  const retry = (discard_preview: boolean): SystemEvent => ({
    type: 'utility_retry',
    session_id: 's1',
    attempt: 3,
    max_retries: 10,
    retry_in_seconds: 5,
    error: 'overloaded',
    discard_preview,
  });
  const compacting = () => apply(apply(loaded(), started), progress('half a doc'));

  it('discards only the output and shows the wait until output resumes', () => {
    let state = apply(compacting(), retry(true));
    expect(state.summaryProgress).toMatchObject({ words: 0, writing: false, retry: { attempt: 3 } });
    expect(state.retry).toBeNull();
    state = apply(state, progress('new'));
    expect(state.summaryProgress).toMatchObject({ words: 1, writing: true });
    expect(state.summaryProgress?.retry).toBeUndefined();
  });

  it('keeps the count when nothing of the failed attempt was shown', () => {
    expect(apply(compacting(), retry(false)).summaryProgress?.words).toBe(3);
  });

  it('never locks a view with no card', () => {
    const state = apply({ ...loaded(), running: true }, retry(true));
    expect(state.compacting).toBe(false);
    expect(state.summaryProgress).toBeNull();
  });
});
