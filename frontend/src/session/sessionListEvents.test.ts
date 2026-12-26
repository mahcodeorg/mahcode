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

  it('drops a fetched compacting flag when the compaction ends either way', () => {
    const busy = [session('a', { status: 'running', compacting: true, activity: 'compacting' })];
    const completed = {
      type: 'compaction_completed' as const,
      session_id: 'a',
      tokens_before: 10,
      tokens_after: 1,
      original_message_count: 2,
      compacted_message_count: 1,
      summary: 'sum',
    };
    for (const event of [completed, { type: 'session_status_changed' as const, session_id: 'a', status: 'idle' as const }]) {
      const [after] = applySessionListEvent(busy, event, NOW).sessions;
      expect(after).toMatchObject({ compacting: false, activity: null });
    }
  });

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

  it('applies model changes without reordering or recreating unrelated items', () => {
    const { sessions, refresh } = applySessionListEvent(
      list,
      { type: 'session_model_changed', session_id: 'b', selected_model: 'openai/gpt-5' },
      NOW,
    );
    expect(refresh).toBe(false);
    expect(sessions.map((s) => s.id)).toEqual(['a', 'b', 'c', 'd']);
    expect(sessions[1]!.selected_model).toBe('openai/gpt-5');
    expect(sessions[0]).toBe(list[0]);
    expect(sessions[2]).toBe(list[2]);
  });

  it('clears selected_model when session_model_changed has null', () => {
    const withModel = [session('a', { selected_model: 'anthropic/claude-4' }), session('b')];
    const { sessions, refresh } = applySessionListEvent(
      withModel,
      { type: 'session_model_changed', session_id: 'a', selected_model: null },
      NOW,
    );
    expect(refresh).toBe(false);
    expect(sessions[0]!.selected_model).toBeNull();
    expect(sessions[1]).toBe(withModel[1]);
  });

  it('requests a refresh for model change on an unknown session', () => {
    const update = applySessionListEvent(
      list,
      { type: 'session_model_changed', session_id: 'zz', selected_model: 'openai/gpt-5' },
      NOW,
    );
    expect(update).toEqual({ sessions: list, refresh: true });
  });

  it('leaves the list untouched for unrelated events', () => {
    const update = applySessionListEvent(list, { type: 'session_idle', session_id: 'a' }, NOW);
    expect(update.sessions).toBe(list);
    expect(update.refresh).toBe(false);
  });
});

describe('unread on session_status_changed', () => {
  const status = (list: SessionRecord[], next: SessionRecord['status']) =>
    applySessionListEvent(list, { type: 'session_status_changed', session_id: 'a', status: next }, NOW).sessions[0]!;

  it.each(['idle', 'completed', 'faulted'] as const)('marks a session unread when it turns %s', (next) => {
    const after = status([session('a', { status: 'running', unread: false, marked_unread: true })], next);
    expect(after).toMatchObject({ unread: true, marked_unread: false, status_changed_at: NOW });
  });

  it('clears unread while running and keeps an explicit mark', () => {
    const after = status([session('a', { unread: true, marked_unread: true })], 'running');
    expect(after).toMatchObject({ unread: false, marked_unread: true });
  });

  it('is unread again after a repeated terminal event, as the server advances status_changed_at', () => {
    const read = session('a', { status: 'idle', unread: false });
    expect(status([read], 'idle').unread).toBe(true);
  });

  it('tracks compaction_started and preserves read state when compaction finishes', () => {
    const read = [session('a', { status: 'idle', unread: false, status_changed_at: '2026-11-01T00:00:00Z' })];
    const started = applySessionListEvent(read, { type: 'compaction_started', session_id: 'a' }, NOW).sessions;
    expect(started[0]!.compacting).toBe(true);
    const finished = status(started, 'idle');
    expect(finished).toMatchObject({
      status: 'idle',
      compacting: false,
      unread: false,
      status_changed_at: '2026-11-01T00:00:00Z',
    });
  });

  it('preserves unread state when a compacting or summarizing session finishes', () => {
    const unread = [session('a', { status: 'running', unread: true, activity: 'summarizing', status_changed_at: '2026-11-01T00:00:00Z' })];
    const finished = status(unread, 'idle');
    expect(finished).toMatchObject({
      status: 'idle',
      compacting: false,
      activity: null,
      unread: true,
      status_changed_at: '2026-11-01T00:00:00Z',
    });
  });
});
