import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { rollupSessionsState, rollupWorkspaceState, sessionUiState } from './status';

function makeSession(overrides: Partial<SessionRecord> & { id: string }): SessionRecord {
  return {
    project_id: 'p1',
    parent_session_id: null,
    agent: 'coder',
    title: 'Test',
    status: 'idle',
    created_at: '2026-12-20T20:00:00Z',
    updated_at: '2026-12-20T20:00:00Z',
    ...overrides,
  };
}

describe('workspace status rollup (§3.5)', () => {
  it('maps server facts to SessionUiState in priority order', () => {
    expect(sessionUiState({ status: 'running', attention: 'permission' })).toBe('needs-you');
    expect(sessionUiState({ status: 'faulted', attention: 'question' })).toBe('needs-you');
    expect(sessionUiState({ status: 'running' })).toBe('working');
    expect(sessionUiState({ status: 'faulted' })).toBe('failed');
    expect(sessionUiState({ status: 'completed', unread: true })).toBe('done-unread');
    expect(sessionUiState({ status: 'idle', unread: true })).toBe('done-unread');
    expect(sessionUiState({ status: 'completed', unread: false })).toBe('done');
    expect(sessionUiState({ status: 'idle', hasTurns: true })).toBe('done');
    expect(sessionUiState({ status: 'idle', hasTurns: false })).toBe('idle');
    expect(sessionUiState({ status: 'idle' })).toBe('idle');
  });

  it('rolls up workspace state with needs-you > failed > working > done-unread > done > idle', () => {
    expect(rollupWorkspaceState([])).toBe('idle');
    expect(rollupWorkspaceState(['idle', 'done'])).toBe('done');
    expect(rollupWorkspaceState(['done', 'done-unread'])).toBe('done-unread');
    expect(rollupWorkspaceState(['done-unread', 'working'])).toBe('working');
    expect(rollupWorkspaceState(['working', 'failed'])).toBe('failed');
    expect(rollupWorkspaceState(['failed', 'needs-you'])).toBe('needs-you');
  });

  it('rolls up directly from SessionRecord array with optional turn counts', () => {
    const sessions = [
      makeSession({ id: 's1', status: 'idle' }),
      makeSession({ id: 's2', status: 'completed', unread: true }),
    ];
    expect(rollupSessionsState(sessions)).toBe('done-unread');

    const withTurns = new Map([['s1', true]]);
    expect(rollupSessionsState([sessions[0]!], withTurns)).toBe('done');
  });
});
