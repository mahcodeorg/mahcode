// Open / pinned state for the telemetry panel. Pinning docks it as a right
// side panel on wide screens (>= 1280px) and is remembered per browser.

import { useCallback, useEffect, useState } from 'react';

const PIN_KEY = 'mahcode.telemetry.pinned';
const WIDE_QUERY = '(min-width: 1280px)';

function readPinned(): boolean {
  try {
    return localStorage.getItem(PIN_KEY) === '1';
  } catch {
    return false;
  }
}

function useMedia(query: string): boolean {
  const [match, setMatch] = useState(() => typeof window !== 'undefined' && window.matchMedia(query).matches);
  useEffect(() => {
    const media = window.matchMedia(query);
    const onChange = () => setMatch(media.matches);
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, [query]);
  return match;
}

export interface TelemetryPanelState {
  /** Floating popover / sheet is open. */
  open: boolean;
  /** Rendered as a docked side panel. */
  docked: boolean;
  canPin: boolean;
  pinned: boolean;
  toggle: () => void;
  close: () => void;
  togglePin: () => void;
}

export function useTelemetryPanel(): TelemetryPanelState {
  const wide = useMedia(WIDE_QUERY);
  const [pinned, setPinned] = useState(readPinned);
  const [open, setOpen] = useState(false);
  const docked = pinned && wide;

  const persist = useCallback((next: boolean) => {
    setPinned(next);
    try {
      localStorage.setItem(PIN_KEY, next ? '1' : '0');
    } catch {
      /* storage blocked */
    }
  }, []);

  const toggle = useCallback(() => {
    if (docked) persist(false);
    else setOpen((v) => !v);
  }, [docked, persist]);

  const close = useCallback(() => {
    setOpen(false);
    if (docked) persist(false);
  }, [docked, persist]);

  const togglePin = useCallback(() => {
    setOpen(false);
    persist(!pinned);
  }, [pinned, persist]);

  // Cmd/Ctrl+I toggles the panel from anywhere in the session view.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'i') {
        event.preventDefault();
        toggle();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [toggle]);

  return { open: open && !docked, docked, canPin: wide, pinned, toggle, close, togglePin };
}
