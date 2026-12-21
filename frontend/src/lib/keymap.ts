// Desktop keyboard shortcut map for the workspace shell (§8).

export type WorkspaceShortcut =
  | 'palette'
  | 'new-workspace'
  | 'split-right'
  | 'split-down'
  | 'close-tab'
  | 'reopen-tab'
  | 'next-tab'
  | 'prev-tab'
  | 'next-group'
  | 'prev-group'
  | 'toggle-sidebar'
  | 'toggle-right-panel';

export interface KeyEventLike {
  key: string;
  metaKey?: boolean;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
}

/**
 * Match a keyboard event against the workspace shortcut map (§8).
 * Accepts either Cmd (`metaKey`) on macOS or Ctrl (`ctrlKey`) on Linux/Windows.
 */
export function matchWorkspaceShortcut(event: KeyEventLike): WorkspaceShortcut | null {
  if (event.key === 'Tab' && event.ctrlKey && !event.metaKey && !event.altKey) {
    return event.shiftKey ? 'prev-tab' : 'next-tab';
  }
  const mod = Boolean(event.metaKey || event.ctrlKey);
  if (!mod || event.altKey) return null;
  const key = event.key.toLowerCase();

  if (key === 'k' && !event.shiftKey) return 'palette';
  if (key === 'n' && !event.shiftKey) return 'new-workspace';
  if (key === '\\' || key === '|') return event.shiftKey ? 'split-down' : 'split-right';
  if (key === 'w' && !event.shiftKey) return 'close-tab';
  if (key === 't' && event.shiftKey) return 'reopen-tab';
  if (key === ']' && !event.shiftKey) return 'next-group';
  if (key === '[' && !event.shiftKey) return 'prev-group';
  if (key === 'b' && !event.shiftKey) return 'toggle-sidebar';
  if (key === 'l' && !event.shiftKey) return 'toggle-right-panel';
  return null;
}

/** Human-readable shortcut list for the Settings > Keyboard section (read-only). */
export const WORKSPACE_SHORTCUT_DOCS: readonly { id: WorkspaceShortcut; label: string; keys: string }[] = [
  { id: 'palette', label: 'Command palette', keys: 'Mod+K' },
  { id: 'new-workspace', label: 'New workspace', keys: 'Mod+N' },
  { id: 'split-right', label: 'Split pane right', keys: 'Mod+\\' },
  { id: 'split-down', label: 'Split pane down', keys: 'Mod+Shift+\\' },
  { id: 'close-tab', label: 'Close tab', keys: 'Mod+W' },
  { id: 'reopen-tab', label: 'Reopen closed tab', keys: 'Mod+Shift+T' },
  { id: 'next-tab', label: 'Next tab', keys: 'Ctrl+Tab' },
  { id: 'prev-tab', label: 'Previous tab', keys: 'Ctrl+Shift+Tab' },
  { id: 'next-group', label: 'Next pane group', keys: 'Mod+]' },
  { id: 'prev-group', label: 'Previous pane group', keys: 'Mod+[' },
  { id: 'toggle-sidebar', label: 'Toggle sidebar', keys: 'Mod+B' },
  { id: 'toggle-right-panel', label: 'Toggle right panel', keys: 'Mod+L' },
];
