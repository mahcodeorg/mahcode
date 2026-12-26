import { useEffect, useState } from 'react';
import { watchViewport, type ViewportBox } from '../../lib/visualViewport';

const COARSE_QUERY = '(pointer: coarse)';

/** True on touch-first devices (phones/tablets); live-updates on change. */
export function useCoarsePointer(): boolean {
  const [coarse, setCoarse] = useState(() => {
    try {
      return typeof window !== 'undefined' && window.matchMedia(COARSE_QUERY).matches;
    } catch {
      return false;
    }
  });
  useEffect(() => {
    let mql: MediaQueryList;
    try {
      mql = window.matchMedia(COARSE_QUERY);
    } catch {
      return;
    }
    const onChange = () => setCoarse(mql.matches);
    mql.addEventListener?.('change', onChange);
    return () => mql.removeEventListener?.('change', onChange);
  }, []);
  return coarse;
}

/**
 * Tracks `window.visualViewport` while `active`, so a `position: fixed` layer
 * can cover exactly the visible area: on iOS the keyboard shrinks only the
 * visual viewport and WKWebView scrolls the page to reveal the focused input,
 * which would otherwise push the top of the layer under the status bar.
 * Returns null when inactive or unsupported (callers fall back to `inset-0`).
 */
export function useVisualViewport(active: boolean): ViewportBox | null {
  const [box, setBox] = useState<ViewportBox | null>(null);

  useEffect(() => {
    if (!active || typeof window === 'undefined' || !window.visualViewport) {
      setBox(null);
      return;
    }
    return watchViewport((next) =>
      setBox((prev) =>
        prev &&
        prev.top === next.top && prev.left === next.left &&
        prev.width === next.width && prev.height === next.height &&
        prev.keyboardOpen === next.keyboardOpen
          ? prev
          : next,
      ),
    );
  }, [active]);

  return active ? box : null;
}
