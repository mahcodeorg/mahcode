import { describe, expect, it } from 'vitest';
import { memoryStore, type KeyValueStore } from './servers';
import { isUnread, loadUnread, markSeen, markUnseen, pruneUnread, saveUnread } from './unread';
import { loadSidebarPrefs, saveSidebarPrefs, toggleCollapsed, DEFAULT_PREFS } from './sidebarPrefs';

const BASE = '2026-11-12T10:00:00.000Z';
const before = { id: 'a', updated_at: '2026-11-12T09:00:00.000Z' };
const after = { id: 'a', updated_at: '2026-11-12T11:00:00.000Z' };

const throwingStore: KeyValueStore = {
  getItem: () => {
    throw new Error('SecurityError');
  },
  setItem: () => {
    throw new Error('QuotaExceededError');
  },
  removeItem: () => {
    throw new Error('SecurityError');
  },
};

describe('unread tracking', () => {
  it('compares never-opened sessions against the baseline', () => {
    const state = loadUnread(memoryStore(), 'srv', BASE);
    expect(isUnread(state, before)).toBe(false);
    expect(isUnread(state, after)).toBe(true);
  });

  it('clears unread when a session is seen, and flags it again on newer activity', () => {
    let state = loadUnread(memoryStore(), 'srv', BASE);
    state = markSeen(state, after);
    expect(isUnread(state, after)).toBe(false);
    expect(isUnread(state, { id: 'a', updated_at: '2026-11-12T12:00:00.000Z' })).toBe(true);
    expect(markSeen(state, after)).toBe(state);
  });

  it('supports manual mark-as-unread', () => {
    const state = markUnseen(markSeen(loadUnread(null, 'srv', BASE), before), 'a');
    expect(isUnread(state, before)).toBe(true);
  });

  it('persists per server and keeps the original baseline', () => {
    const store = memoryStore();
    const first = markSeen(loadUnread(store, 'srv', BASE), after);
    saveUnread(store, 'srv', first);
    const reloaded = loadUnread(store, 'srv', '2030-01-01T00:00:00.000Z');
    expect(reloaded).toEqual(first);
    expect(loadUnread(store, 'other', '2030-01-01T00:00:00.000Z').seen).toEqual({});
  });

  it('survives broken storage and corrupt data', () => {
    expect(loadUnread(throwingStore, 'srv', BASE)).toEqual({ baseline: BASE, seen: {} });
    expect(() => saveUnread(throwingStore, 'srv', { baseline: BASE, seen: {} })).not.toThrow();
    const store = memoryStore({ 'mahcode.lastSeen.v1.srv': '{nope' });
    expect(loadUnread(store, 'srv', BASE)).toEqual({ baseline: BASE, seen: {} });
  });

  it('prunes entries of deleted sessions', () => {
    const state = markSeen(markSeen(loadUnread(null, 'srv', BASE), before), { id: 'b', updated_at: BASE });
    expect(Object.keys(pruneUnread(state, new Set(['b'])).seen)).toEqual(['b']);
    const kept = pruneUnread(state, new Set(['a', 'b']));
    expect(kept).toBe(state);
  });
});

describe('sidebar prefs', () => {
  it('round-trips and toggles collapsed projects', () => {
    const store = memoryStore();
    expect(loadSidebarPrefs(store, 'srv')).toEqual(DEFAULT_PREFS);
    const prefs = { ...toggleCollapsed(DEFAULT_PREFS, 'p1'), sort: 'name' as const, showArchived: true };
    saveSidebarPrefs(store, 'srv', prefs);
    expect(loadSidebarPrefs(store, 'srv')).toEqual({ collapsed: ['p1'], favorites: [], sort: 'name', showArchived: true });
    expect(toggleCollapsed(prefs, 'p1').collapsed).toEqual([]);
    expect(loadSidebarPrefs(throwingStore, 'srv')).toEqual(DEFAULT_PREFS);
  });
});
