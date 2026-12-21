// Global workspace shortcuts (§8): palette, new workspace, panel toggles.

import { useEffect, useRef } from 'react';
import { matchWorkspaceShortcut, type WorkspaceShortcut } from '../lib/keymap';

/** True while an IME composition is in progress (the key belongs to the IME). */
export function isComposing(event: Pick<KeyboardEvent, 'isComposing' | 'keyCode'>): boolean {
  return event.isComposing || event.keyCode === 229;
}

export function useShellShortcuts(handlers: Partial<Record<WorkspaceShortcut, () => void>>): void {
  const ref = useRef(handlers);
  ref.current = handlers;
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isComposing(event)) return;
      const shortcut = matchWorkspaceShortcut(event);
      const run = shortcut ? ref.current[shortcut] : undefined;
      if (!run) return;
      event.preventDefault();
      run();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);
}
