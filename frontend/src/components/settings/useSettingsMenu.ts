import { useCallback, useEffect, useRef, useState } from 'react';
import { useBackDismiss } from '../ui/useBackDismiss';

const HINT_KEY = 'mahcode.settingsMenuSeen';

function hintSeen(): boolean {
  try {
    return window.localStorage.getItem(HINT_KEY) !== null;
  } catch {
    return false;
  }
}

/** State of the phone settings menu: open/closed, back button, focus and the first-time hint. */
export function useSettingsMenu(phone: boolean) {
  const [open, setOpen] = useState(false);
  const [hint, setHint] = useState(() => !hintSeen());
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLElement>(null);
  const wasOpen = useRef(false);
  const { arm, release } = useBackDismiss(useCallback(() => setOpen(false), []));

  const dismissHint = useCallback(() => {
    setHint(false);
    try {
      window.localStorage.setItem(HINT_KEY, '1');
    } catch {
      /* private mode: the hint just comes back */
    }
  }, []);
  const show = useCallback(() => {
    arm();
    dismissHint();
    setOpen(true);
  }, [arm, dismissHint]);
  /** `then` runs after the menu's history entry is gone. */
  const hide = useCallback(
    (then?: () => void) => {
      setOpen(false);
      release(then);
    },
    [release],
  );

  // Rotating to a wide screen swaps the menu for the sidebar.
  useEffect(() => {
    if (!phone && open) hide();
  }, [phone, open, hide]);

  // Focus moves to the current section on opening (not the filter, which would
  // raise the keyboard) and back to the menu button on closing.
  useEffect(() => {
    if (open) {
      const panel = panelRef.current;
      const target = panel?.querySelector<HTMLElement>('[aria-current="page"]') ?? panel?.querySelector('button');
      target?.focus({ preventScroll: true });
    } else if (wasOpen.current) {
      buttonRef.current?.focus({ preventScroll: true });
    }
    wasOpen.current = open;
  }, [open]);

  return { open, show, hide, hint, dismissHint, buttonRef, panelRef };
}
