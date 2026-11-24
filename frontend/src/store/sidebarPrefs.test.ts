import { describe, expect, it } from 'vitest';
import type { KeyValueStore } from './servers';
import { DEFAULT_PREFS, loadSidebarPrefs, saveSidebarPrefs, toggleFavorite } from './sidebarPrefs';

function memoryStore(initial: Record<string, string> = {}): KeyValueStore {
  const data = new Map(Object.entries(initial));
  return {
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => {
      data.set(key, value);
    },
    removeItem: (key) => {
      data.delete(key);
    },
  };
}

describe('sidebarPrefs', () => {
  it('toggles favourite project ids on and off', () => {
    const added = toggleFavorite(DEFAULT_PREFS, 'p1');
    expect(added.favorites).toEqual(['p1']);
    const addedSecond = toggleFavorite(added, 'p2');
    expect(addedSecond.favorites).toEqual(['p1', 'p2']);
    const removed = toggleFavorite(addedSecond, 'p1');
    expect(removed.favorites).toEqual(['p2']);
  });

  it('round-trips favourites through saveSidebarPrefs and loadSidebarPrefs', () => {
    const store = memoryStore();
    const prefs = toggleFavorite(DEFAULT_PREFS, 'proj-1');
    saveSidebarPrefs(store, 'srv-1', prefs);
    expect(loadSidebarPrefs(store, 'srv-1')).toEqual(prefs);
  });

  it('defaults favorites to [] for legacy payloads and filters non-string entries', () => {
    const legacy = memoryStore({
      'mahcode.sidebar.v1.srv-1': JSON.stringify({ collapsed: ['p1'], sort: 'name', showArchived: true }),
    });
    expect(loadSidebarPrefs(legacy, 'srv-1')).toEqual({
      collapsed: ['p1'],
      favorites: [],
      sort: 'name',
      showArchived: true,
    });

    const dirty = memoryStore({
      'mahcode.sidebar.v1.srv-1': JSON.stringify({ favorites: ['p1', 42, null, 'p2'] }),
    });
    expect(loadSidebarPrefs(dirty, 'srv-1').favorites).toEqual(['p1', 'p2']);
  });
});
