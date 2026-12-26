import { isKeyboardOpen } from './termTouch';

export interface ViewportBox {
  top: number;
  left: number;
  width: number;
  height: number;
  /** Pinch zoom factor; 1 when not zoomed. */
  scale: number;
  keyboardOpen: boolean;
}

interface Baseline {
  width: number;
  height: number;
}

function readBox(vv: VisualViewport, baseline: Baseline): ViewportBox {
  // Zoom shrinks the visual viewport just like a keyboard: compare in unzoomed pixels.
  const scale = vv.scale || 1;
  const width = vv.width * scale;
  const height = vv.height * scale;
  // Baseline = tallest viewport seen at this width (rotation resets it). The
  // root's clientHeight ignores the iOS keyboard, so it also holds when the
  // rotation happens with the keyboard already up.
  if (Math.abs(baseline.width - width) > 1) {
    baseline.width = width;
    baseline.height = 0;
  }
  baseline.height = Math.max(baseline.height, height, window.innerHeight, document.documentElement.clientHeight);
  return {
    top: vv.offsetTop,
    left: vv.offsetLeft,
    width: vv.width,
    height: vv.height,
    scale,
    keyboardOpen: isKeyboardOpen(height, baseline.height),
  };
}

/**
 * Reports `window.visualViewport` now and on every change, at most once a
 * frame. Does nothing where the API is missing.
 */
export function watchViewport(onBox: (box: ViewportBox) => void): () => void {
  const vv = typeof window === 'undefined' ? null : window.visualViewport;
  if (!vv) return () => {};
  const baseline: Baseline = { width: 0, height: 0 };
  let frame = 0;
  const update = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => onBox(readBox(vv, baseline)));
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
}
