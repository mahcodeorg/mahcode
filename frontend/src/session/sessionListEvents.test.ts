import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { applySessionListEvent } from './sessionListEvents';

const NOW = '2026-11-12T10:00:00.000Z';

function session(id: string, extra: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id,
    project_id: 'p',
    parent_session_id: null,
    agent: 'Code',
    title: id,
    status: 'idle',
    created_at: '2026-11-01T00:00:00Z',
    updated_at: '2026-11-01T00:00:00Z',
    ...extra,
  };
}

describe('applySessionListEvent', () => {
  const list = [session('a'), session('b'), session('c', { parent_session_id: 'a' }), session('d', { parent_session_id: 'c' })];

  it('applies pin/archive metadata changes', () => {
    const { sessions, refresh } = applySessionListEvent(
      list,
      { type: 'session_metadata_changed', session_id: 'b', pinned_at: NOW, archived_at: null },
      NOW,
    );
    expect(refresh).toBe(false);
    expect(sessions.find((s) => s.id === 'b')).toMatchObject({ pinned_at: NOW, archived_at: null });
    expect(sessions.find((s) => s.id === 'a')).toBe(list[0]);
  });

  it('requests a refresh for metadata on an unknown session', () => {
    const update = applySessionListEvent(list, { type: 'session_metadata_changed', session_id: 'zz', pinned_at: null, archived_at: NOW }, NOW);
    expect(update).toEqual({ sessions: list, refresh: true });
  });

  it('removes a deleted session together with its subagent tree', () => {
    const { sessions, refresh } = applySessionListEvent(list, { type: 'session_deleted', session_id: 'a' }, NOW);
    expect(refresh).toBe(false);
    expect(sessions.map((s) => s.id)).toEqual(['b']);
  });

  it('ignores deletes of unknown sessions', () => {
    expect(applySessionListEvent(list, { type: 'session_deleted', session_id: 'zz' }, NOW)).toEqual({ sessions: list, refresh: false });
  });

  it('renames, updates status, and refreshes on creation', () => {
    const renamed = applySessionListEvent(list, { type: 'session_renamed', session_id: 'a', title: 'New' }, NOW);
    expect(renamed.sessions[0]!.title).toBe('New');
    const running = applySessionListEvent(list, { type: 'session_status_changed', session_id: 'b', status: 'running' }, NOW);
    expect(running.sessions[1]!).toMatchObject({ status: 'running', updated_at: NOW, status_changed_at: NOW });
    expect(applySessionListEvent(list, { type: 'session_created', session_id: 'x' }, NOW).refresh).toBe(true);
  });

  it('leaves the list untouched for unrelated events', () => {
    const update = applySessionListEvent(list, { type: 'session_idle', session_id: 'a' }, NOW);
    expect(update.sessions).toBe(list);
    expect(update.refresh).toBe(false);
  });
});
