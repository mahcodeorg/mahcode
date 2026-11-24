// Persisted sidebar preferences per server: collapsed projects, sort order,
// and whether archived sessions are shown.

import type { SidebarSort } from '../session/sidebarModel';
import type { KeyValueStore } from './servers';

const PREFIX = 'mahcode.sidebar.v1.';

export interface SidebarPrefs {
  collapsed: string[];
  favorites: string[];
  sort: SidebarSort;
  showArchived: boolean;
}

export const DEFAULT_PREFS: SidebarPrefs = { collapsed: [], favorites: [], sort: 'recent', showArchived: false };

export function loadSidebarPrefs(store: KeyValueStore | null, serverId: string): SidebarPrefs {
  try {
    const raw = store?.getItem(PREFIX + serverId);
    if (!raw) return DEFAULT_PREFS;
    const parsed = JSON.parse(raw) as Partial<SidebarPrefs>;
    return {
      collapsed: Array.isArray(parsed.collapsed) ? parsed.collapsed.filter((id): id is string => typeof id === 'string') : [],
      favorites: Array.isArray(parsed.favorites) ? parsed.favorites.filter((id): id is string => typeof id === 'string') : [],
      sort: parsed.sort === 'name' ? 'name' : 'recent',
      showArchived: parsed.showArchived === true,
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function saveSidebarPrefs(store: KeyValueStore | null, serverId: string, prefs: SidebarPrefs): void {
  try {
    store?.setItem(PREFIX + serverId, JSON.stringify(prefs));
  } catch {
    /* storage unavailable */
  }
}

export function toggleCollapsed(prefs: SidebarPrefs, projectId: string): SidebarPrefs {
  const collapsed = prefs.collapsed.includes(projectId)
    ? prefs.collapsed.filter((id) => id !== projectId)
    : [...prefs.collapsed, projectId];
  return { ...prefs, collapsed };
}

export function toggleFavorite(prefs: SidebarPrefs, projectId: string): SidebarPrefs {
  const favorites = prefs.favorites.includes(projectId)
    ? prefs.favorites.filter((id) => id !== projectId)
    : [...prefs.favorites, projectId];
  return { ...prefs, favorites };
}
