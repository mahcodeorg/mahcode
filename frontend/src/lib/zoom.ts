// Pan/zoom math for the image lightbox.
//
// The image is drawn with `transform: translate(x, y) scale(scale)` and
// `transform-origin: center`, so a point at offset `q` from the image's
// layout centre lands at `t + scale * q` on screen. All points here are
// offsets from that layout centre, in CSS pixels.

export const MIN_SCALE = 1;
export const MAX_SCALE = 8;
/** Zoom level a double-tap / double-click jumps to. */
export const DOUBLE_TAP_SCALE = 2.5;

export interface View {
  scale: number;
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

export const IDENTITY: View = { scale: 1, x: 0, y: 0 };

export function clampScale(scale: number): number {
  if (!Number.isFinite(scale)) return MIN_SCALE;
  return Math.min(MAX_SCALE, Math.max(MIN_SCALE, scale));
}

/**
 * Keeps the zoomed image covering the view: it may be dragged until its edge
 * reaches the edge of its unzoomed box, never further. At scale 1 there is
 * nothing to pan.
 */
export function clampPan(view: View, size: Size): View {
  const scale = clampScale(view.scale);
  if (scale <= MIN_SCALE) return IDENTITY;
  const maxX = ((scale - 1) * size.width) / 2;
  const maxY = ((scale - 1) * size.height) / 2;
  return {
    scale,
    x: Math.min(maxX, Math.max(-maxX, view.x)),
    y: Math.min(maxY, Math.max(-maxY, view.y)),
  };
}

/** Zoom to `nextScale` keeping the image point under `point` fixed on screen. */
export function zoomAt(view: View, point: { x: number; y: number }, nextScale: number, size: Size): View {
  const scale = clampScale(nextScale);
  const ratio = scale / view.scale;
  return clampPan(
    {
      scale,
      x: point.x - (point.x - view.x) * ratio,
      y: point.y - (point.y - view.y) * ratio,
    },
    size,
  );
}

/** Move by a screen-space delta. */
export function panBy(view: View, dx: number, dy: number, size: Size): View {
  return clampPan({ ...view, x: view.x + dx, y: view.y + dy }, size);
}

/** Scale factor for a wheel event: trackpad pinch (ctrlKey) is finer-grained. */
export function wheelFactor(deltaY: number, pinch: boolean): number {
  return Math.exp(-deltaY * (pinch ? 0.01 : 0.0015));
}

/** Double-tap: zoom in about the tap point, or back out when zoomed. */
export function toggleZoom(view: View, point: { x: number; y: number }, size: Size): View {
  return view.scale > MIN_SCALE ? IDENTITY : zoomAt(view, point, DOUBLE_TAP_SCALE, size);
}
