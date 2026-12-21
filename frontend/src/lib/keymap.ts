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
