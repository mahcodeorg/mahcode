import { describe, expect, it } from 'vitest';
import { PINNED_TABS_MAX_ITEMS } from '../api/uiState';
import type { SessionRecord } from '../api/types';
import {
  createSessionPinnedTab,
  createViewPinnedTab,
  findPinnedTab,
  isTabPinned,
  pinTab,
  removePinnedSession,
  reorderPinnedTab,
  tabKindLabel,
  unpinTab,
} from './pinnedTabs';

function session(id: string, title: string, extra: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id,
    project_id: 'p1',
    workspace_id: 'w1',
    parent_session_id: null,
    agent: 'coder',
    title,
    status: 'idle',
    created_at: '2026-12-20T00:00:00Z',
    updated_at: '2026-12-20T00:00:00Z',
    ...extra,
  };
}

describe('pinnedTabs helpers', () => {
  it('creates deterministic session and extensible view pinned tabs', () => {
    const s = createSessionPinnedTab(session('s1', 'Auth refactor', { workspace_id: 'w2', project_id: 'p9' }));
    expect(s).toEqual({
      id: 'pin:session:s1',
      kind: 'session',
      ref: 's1',
      title: 'Auth refactor',
      workspace_id: 'w2',
      project_id: 'p9',
    });

    const mem = createViewPinnedTab('memories', 'memories', 'Memories');
    expect(mem).toEqual({ id: 'pin:memories:memories', kind: 'memories', ref: 'memories', title: 'Memories' });

    const auto = createViewPinnedTab('automations', 'automations');
    expect(auto.id).toBe('pin:automations:automations');
    expect(tabKindLabel('memories')).toBe('Memories');
    expect(tabKindLabel('automations')).toBe('Automations');
  });

  it('pins, deduplicates, inserts at index, and enforces max limit', () => {
    const a = createSessionPinnedTab(session('a', 'Alpha'));
    const b = createSessionPinnedTab(session('b', 'Bravo'));
    const c = createViewPinnedTab('memories', 'memories', 'Memories');

    let list = pinTab([], a);
    list = pinTab(list, b);
    expect(list.map((t) => t.ref)).toEqual(['a', 'b']);

    // Duplicate without index is a no-op.
    expect(pinTab(list, a)).toBe(list);

    // Duplicate with index reorders in place.
    const moved = pinTab(list, b, 0);
    expect(moved.map((t) => t.ref)).toEqual(['b', 'a']);

    // Insert at specific index.
    const inserted = pinTab(list, c, 1);
    expect(inserted.map((t) => t.kind)).toEqual(['session', 'memories', 'session']);
    expect(isTabPinned(inserted, 'memories', 'memories')).toBe(true);
    expect(findPinnedTab(inserted, 'session', 'a')?.id).toBe('pin:session:a');

    // Enforces max item limit.
    const full = Array.from({ length: PINNED_TABS_MAX_ITEMS }, (_, i) =>
      createSessionPinnedTab(session(`s-${i}`, `S ${i}`)),
    );
    expect(pinTab(full, createSessionPinnedTab(session('overflow', 'Overflow')))).toBe(full);
  });

  it('unpins, removes deleted sessions, and reorders accurately', () => {
    const a = createSessionPinnedTab(session('a', 'Alpha'));
    const b = createSessionPinnedTab(session('b', 'Bravo'));
    const c = createViewPinnedTab('automations', 'automations', 'Automations');
    const list = [a, b, c];

    expect(reorderPinnedTab(list, c.id, 0).map((t) => t.id)).toEqual([c.id, a.id, b.id]);
    expect(reorderPinnedTab(list, a.id, 2).map((t) => t.id)).toEqual([b.id, c.id, a.id]);
    expect(reorderPinnedTab(list, a.id, 0)).toBe(list);

    expect(unpinTab(list, b.id).map((t) => t.id)).toEqual([a.id, c.id]);
    expect(unpinTab(list, 'missing')).toBe(list);

    expect(removePinnedSession(list, 'a').map((t) => t.id)).toEqual([b.id, c.id]);
    expect(removePinnedSession(list, 'nonexistent')).toBe(list);
  });
});
