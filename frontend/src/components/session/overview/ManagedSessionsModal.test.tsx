import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../../api/types';
import {
  MANAGED_SESSIONS_PREVIEW_LIMIT,
  filterManagedSessions,
  managedSessionDotClass,
  managedSessionLabel,
  sortManagedSessions,
} from './ManagedSessionsModal';

function makeSession(id: string, overrides: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id,
    project_id: 'p1',
    parent_session_id: null,
    owner_session_id: 'sess-bot-1',
    agent: 'coder',
    title: `Session ${id}`,
    status: 'idle',
    selected_model: 'anthropic/claude-sonnet-4',
    created_at: '2026-12-22T10:00:00Z',
    updated_at: '2026-12-22T10:00:00Z',
    ...overrides,
  };
}

describe('ManagedSessionsModal helpers', () => {
  it('sets preview limit to 5', () => {
    expect(MANAGED_SESSIONS_PREVIEW_LIMIT).toBe(5);
  });

  it('sorts running sessions first, then most recently updated descending', () => {
    const sorted = sortManagedSessions([
      makeSession('old-idle', { updated_at: '2026-12-22T01:00:00Z' }),
      makeSession('new-idle', { updated_at: '2026-12-22T12:00:00Z' }),
      makeSession('old-run', { status: 'running', updated_at: '2026-12-22T02:00:00Z' }),
      makeSession('new-run', { status: 'running', updated_at: '2026-12-22T11:00:00Z' }),
    ]);

    expect(sorted.map((s) => s.id)).toEqual(['new-run', 'old-run', 'new-idle', 'old-idle']);
  });

  it('filters sessions by title, agent, status, or attention (case-insensitive)', () => {
    const list = [
      makeSession('1', { title: 'Fix auth bug', agent: 'coder', status: 'running' }),
      makeSession('2', { title: 'Review PR #99', agent: 'reviewer', status: 'idle', attention: 'question' }),
      makeSession('3', { title: 'Deploy build', agent: 'ops', status: 'faulted' }),
    ];

    expect(filterManagedSessions(list, '').map((s) => s.id)).toEqual(['1', '2', '3']);
    expect(filterManagedSessions(list, 'AUTH').map((s) => s.id)).toEqual(['1']);
    expect(filterManagedSessions(list, 'reviewer').map((s) => s.id)).toEqual(['2']);
    expect(filterManagedSessions(list, 'question').map((s) => s.id)).toEqual(['2']);
    expect(filterManagedSessions(list, 'faulted').map((s) => s.id)).toEqual(['3']);
    expect(filterManagedSessions(list, 'nonexistent')).toEqual([]);
  });

  it('formats labels and dot classes consistently', () => {
    expect(managedSessionLabel(makeSession('x', { title: '  My Task  ' }))).toBe('My Task');
    expect(managedSessionLabel(makeSession('x', { title: '', agent: 'researcher' }))).toBe('researcher');
    expect(managedSessionDotClass(makeSession('x', { status: 'running' }))).toContain('pulse-dot');
    expect(managedSessionDotClass(makeSession('x', { attention: 'permission' }))).toBe('bg-warn');
    expect(managedSessionDotClass(makeSession('x', { status: 'faulted' }))).toBe('bg-danger');
  });
});
