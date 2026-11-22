import { useEffect, useRef, useState } from 'react';
import { isKeyboardOpen } from '../../lib/termTouch';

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

export interface ViewportBox {
  top: number;
  left: number;
  width: number;
  height: number;
  keyboardOpen: boolean;
}

function readBox(baseline: { width: number; height: number }): ViewportBox | null {
  const vv = window.visualViewport;
  if (!vv) return null;
  // Baseline = tallest viewport seen at this width (rotation resets it).
  if (Math.abs(baseline.width - vv.width) > 1) {
    baseline.width = vv.width;
    baseline.height = 0;
  }
  baseline.height = Math.max(baseline.height, vv.height, window.innerHeight);
  return {
    top: vv.offsetTop,
    left: vv.offsetLeft,
    width: vv.width,
    height: vv.height,
    keyboardOpen: isKeyboardOpen(vv.height, baseline.height),
  };
}

/**
 * Tracks `window.visualViewport` while `active`, so a `position: fixed` layer
 * can cover exactly the visible area: on iOS the keyboard shrinks only the
 * visual viewport and WKWebView scrolls the page to reveal the focused input,
 * which would otherwise push the top of the layer under the status bar.
 * Returns null when inactive or unsupported (callers fall back to `inset-0`).
 */
export function useVisualViewport(active: boolean): ViewportBox | null {
  const baseline = useRef({ width: 0, height: 0 });
  const [box, setBox] = useState<ViewportBox | null>(null);

  useEffect(() => {
    if (!active || typeof window === 'undefined' || !window.visualViewport) {
      setBox(null);
      return;
    }
    const vv = window.visualViewport;
    let frame = 0;
    const update = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const next = readBox(baseline.current);
        setBox((prev) =>
          prev && next &&
          prev.top === next.top && prev.left === next.left &&
          prev.width === next.width && prev.height === next.height &&
          prev.keyboardOpen === next.keyboardOpen
            ? prev
            : next,
        );
      });
    };
    update();
    vv.addEventListener('resize', update);
    vv.addEventListener('scroll', update);
    window.addEventListener('orientationchange', update);
    return () => {
      cancelAnimationFrame(frame);
      vv.removeEventListener('resize', update);
      vv.removeEventListener('scroll', update);
      window.removeEventListener('orientationchange', update);
    };
  }, [active]);

  return active ? box : null;
}
