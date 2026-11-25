import { describe, expect, it } from 'vitest';
import type { ActiveMigration, SessionRecord } from '../api/types';
import { sessionReducer } from './reducer';
import { initialSessionState } from './state';

const SAMPLE_MIGRATION: ActiveMigration = {
  from: 'Codex',
  from_key: 'codex',
  to: 'Claude Code',
  to_key: 'claude_code',
  model: 'Opus (claude-code/opus)',
  strategy: 'summarize',
  summary_model: 'Gemini 4 Hydrogen (Medium)',
  headline: 'Summarizing with Gemini 4 Hydrogen (Medium) and migrating to Claude Code from Codex',
};

describe('sessionReducer migration events and hydration', () => {
  it('tracks session_migration_started and clears on session_migration_finished', () => {
    let state = initialSessionState('s1');
    state = sessionReducer(state, {
      type: 'event',
      now: 1000,
      event: {
        type: 'session_migration_started',
        session_id: 's1',
        ...SAMPLE_MIGRATION,
      },
    });
    expect(state.migration).toEqual(SAMPLE_MIGRATION);

    state = sessionReducer(state, {
      type: 'event',
      now: 2000,
      event: {
        type: 'session_migration_finished',
        session_id: 's1',
        headline: SAMPLE_MIGRATION.headline,
        carried: 10,
        omitted: 0,
        method: 'direct',
      },
    });
    expect(state.migration).toBeNull();
  });

  it('hydrates active migration from SessionRecord on reconnect', () => {
    const session: SessionRecord = {
      id: 's1',
      project_id: 'p1',
      parent_session_id: null,
      agent: 'claude-code',
      title: 'Test',
      status: 'running',
      created_at: '2026-11-25T00:00:00Z',
      updated_at: '2026-11-25T00:00:00Z',
      migration: SAMPLE_MIGRATION,
    };
    const state = sessionReducer(initialSessionState('s1'), {
      type: 'hydrate',
      messages: [],
      session,
      now: 1000,
    });
    expect(state.migration).toEqual(SAMPLE_MIGRATION);
  });
});
