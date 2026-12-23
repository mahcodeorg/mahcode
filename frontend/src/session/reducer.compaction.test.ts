import { describe, expect, it } from 'vitest';
import type { SystemEvent } from '../api/types';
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

describe('sessionReducer compaction preview', () => {
  it('resets the preview and records the start time', () => {
    const state = apply({ ...loaded(), summaryPreview: { text: 'stale', thinking: 'old' } }, started, 500);
    expect(state.summaryPreview).toEqual({ text: '', thinking: '' });
    expect(state.compactingSince).toBe(500);
  });

  it('accumulates text and thinking while compacting', () => {
    let state = apply(loaded(), started, 500);
    state = apply(state, progress('hm ', true));
    state = apply(state, progress('## Check'));
    state = apply(state, progress('point'));
    expect(state.summaryPreview).toEqual({ text: '## Checkpoint', thinking: 'hm ' });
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

  it.each(endings)('clears the preview on %s', (_name, ending) => {
    let state = apply(loaded(), started);
    state = apply(state, progress('text'));
    state = apply(state, ending);
    expect(state.compacting).toBe(false);
    expect(state.compactingSince).toBeNull();
    expect(state.summaryPreview).toBeNull();
  });

  it('shows the card to a view that missed the start', () => {
    const state = apply(loaded(), progress('tail'), 700);
    expect(state.compacting).toBe(true);
    expect(state.compactingSince).toBe(700);
    expect(state.summaryPreview?.text).toBe('tail');
  });

  it('does not treat handoff progress as compaction', () => {
    let state: SessionViewState = { ...loaded(), handoff: { model: 'm', override_current: false } };
    state = apply(state, progress('doc'));
    state = apply(state, { type: 'turn_completed', session_id: 's1', duration_ms: 1 });
    expect(state.compacting).toBe(false);
    expect(state.summaryPreview?.text).toBe('doc');
  });
});
