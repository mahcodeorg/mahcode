import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord, SystemEvent } from '../api/types';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

const record = (extra: Partial<SessionRecord>): SessionRecord => ({
  id: 's1',
  project_id: 'p1',
  parent_session_id: null,
  agent: 'Code',
  title: 'Test',
  status: 'running',
  status_changed_at: '2026-12-23T00:00:00Z',
  created_at: '2026-12-23T00:00:00Z',
  updated_at: '2026-12-23T00:00:00Z',
  ...extra,
});

const open = (extra: Partial<SessionRecord>, previous = initialSessionState('s1'), now = 100_000): SessionViewState =>
  sessionReducer(previous, { type: 'hydrate', messages: [] as MessageRecord[], session: record(extra), now });

const apply = (state: SessionViewState, event: SystemEvent, now = 101_000): SessionViewState =>
  sessionReducer(state, { type: 'event', now, event });

const snapshot = { words: 40, writing: true, thinking: false, queued: false };

const handoff = { model: 'm', override_current: false };
const migration = {
  from: 'Codex',
  from_key: 'codex',
  to: 'mahcode',
  to_key: 'native',
  model: null,
  strategy: 'summarize',
  summary_model: null,
  headline: 'h',
};

describe('opening a session mid-operation', () => {
  it('restores the stage and the real start of a compaction', () => {
    const state = open({ compacting: true, summary_progress: { ...snapshot, compaction_ms: 30_000 } });
    expect(state.compactingSince).toBe(70_000);
    expect(state.summaryProgress).toMatchObject({ words: 40, writing: true });
  });

  it('restores the start of a handoff and a migration', () => {
    const state = open({
      handoff,
      migration,
      summary_progress: { ...snapshot, handoff_ms: 5_000, migration_ms: 9_000 },
    });
    expect([state.handoffSince, state.migrationSince]).toEqual([95_000, 91_000]);
  });

  it('keeps counting from the daemon total as output continues', () => {
    let state = open({ compacting: true, summary_progress: { ...snapshot, compaction_ms: 1 } });
    state = apply(state, { type: 'session_summary_progress', session_id: 's1', delta: ' more', words: 41 });
    expect(state.summaryProgress?.words).toBe(41);
  });

  it('takes the fetched start over what a reconnecting view had', () => {
    let state = open({ compacting: true });
    state = open({ compacting: true, summary_progress: { ...snapshot, compaction_ms: 60_000 } }, state, 200_000);
    expect(state.compactingSince).toBe(140_000);
  });
});

describe('clearing handoff and migration progress', () => {
  const finishedHandoff = (error: string | null): SystemEvent => ({
    type: 'session_handoff_finished',
    session_id: 's1',
    new_session_id: null,
    error,
  });

  it.each([
    ['success', null],
    ['failure', 'provider exploded'],
    ['cancel', null],
  ])('clears a handoff on %s', (_name, error) => {
    const state = apply(open({ handoff }), finishedHandoff(error));
    expect([state.handoff, state.handoffSince, state.summaryProgress]).toEqual([null, null, null]);
  });

  it('clears a migration when it ends', () => {
    const state = apply(open({ migration }), {
      type: 'session_migration_finished',
      session_id: 's1',
      headline: 'h',
      carried: 0,
      omitted: 0,
      method: 'direct',
    });
    expect([state.migration, state.migrationSince, state.summaryProgress]).toEqual([null, null, null]);
  });
});
