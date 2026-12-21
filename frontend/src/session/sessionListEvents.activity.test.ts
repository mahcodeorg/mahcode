import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { applySessionListEvent } from './sessionListEvents';

function session(id: string): SessionRecord {
  return {
    id,
    project_id: 'p1',
    parent_session_id: null,
    agent: 'claude-code',
    title: 'Test',
    status: 'idle',
    created_at: '2026-12-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
  };
}

describe('applySessionListEvent activity marker', () => {
  it('marks a session as summarizing when a summarize migration starts', () => {
    const update = applySessionListEvent([session('s1')], {
      type: 'session_migration_started',
      session_id: 's1',
      from: 'Codex',
      from_key: 'codex',
      to: 'Claude Code',
      to_key: 'claude_code',
      strategy: 'summarize',
      headline: 'Summarizing…',
    }, '2026-12-01T00:00:00Z');
    expect(update.sessions[0]?.activity).toBe('summarizing');
  });

  it('marks a session as migrating for a non-summarize migration', () => {
    const update = applySessionListEvent([session('s1')], {
      type: 'session_migration_started',
      session_id: 's1',
      from: 'Codex',
      from_key: 'codex',
      to: 'Claude Code',
      to_key: 'claude_code',
      strategy: 'as_is',
      headline: 'Migrating…',
    }, '2026-12-01T00:00:00Z');
    expect(update.sessions[0]?.activity).toBe('migrating');
  });

  it('marks a session as handing off and clears it afterwards', () => {
    let update = applySessionListEvent([session('s1')], {
      type: 'session_handoff_started',
      session_id: 's1',
      model: 'glm-5.3-flash',
    }, '2026-12-01T00:00:00Z');
    expect(update.sessions[0]?.activity).toBe('handoff');

    update = applySessionListEvent(update.sessions, {
      type: 'session_handoff_finished',
      session_id: 's1',
    }, '2026-12-01T00:00:00Z');
    expect(update.sessions[0]?.activity).toBeNull();
  });
});
