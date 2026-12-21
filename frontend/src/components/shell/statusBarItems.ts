// Which status-bar items the user hides (checklist on right-click), kept in
// the active host's synced UI prefs as `panels.status_bar_hidden`.

export interface StatusBarItemDef {
  id: string;
  label: string;
}

export const STATUS_BAR_ITEMS: readonly StatusBarItemDef[] = [
  { id: 'host', label: 'Host connection' },
  { id: 'sessions', label: 'Session activity' },
  { id: 'quota', label: 'Provider quotas' },
  { id: 'processes', label: 'Background processes' },
  { id: 'relay', label: 'Relay status' },
  { id: 'branch', label: 'Git branch' },
  { id: 'version', label: 'Version' },
];

export function isItemVisible(hidden: readonly string[] | undefined, id: string): boolean {
  return !hidden?.includes(id);
}

/** New hidden list with `id` flipped; unknown ids are kept out. */
export function toggleItem(hidden: readonly string[] | undefined, id: string): string[] {
  const known = (hidden ?? []).filter((h) => STATUS_BAR_ITEMS.some((i) => i.id === h));
  if (!STATUS_BAR_ITEMS.some((i) => i.id === id)) return known;
  return known.includes(id) ? known.filter((h) => h !== id) : [...known, id];
}
