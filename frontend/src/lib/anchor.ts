/** Geometry for popovers anchored to a trigger element with `position: fixed`. */

export interface AnchorRect {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

export interface Viewport {
  width: number;
  height: number;
}

export interface AnchorOptions {
  /** Preferred side; flips when the other side has meaningfully more room. */
  side: 'up' | 'down';
  /** Which trigger edge the popover lines up with horizontally. */
  align: 'start' | 'end';
  width: number;
  /** Desired maximum height of the popover surface. */
  maxHeight: number;
  /** Distance between trigger and popover. */
  gap?: number;
  /** Minimum distance kept from every viewport edge. */
  margin?: number;
}

/** Fixed-position CSS values. Exactly one of `top` / `bottom` is set. */
export interface AnchorPlacement {
  side: 'up' | 'down';
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  maxHeight: number;
}

/** Below this much room on the preferred side, flip if the other side is roomier. */
const MIN_COMFORTABLE = 240;

export function placeAnchored(anchor: AnchorRect, viewport: Viewport, options: AnchorOptions): AnchorPlacement {
  const gap = options.gap ?? 8;
  const margin = options.margin ?? 8;
  const width = Math.max(0, Math.min(options.width, viewport.width - margin * 2));

  const preferredLeft = options.align === 'start' ? anchor.left : anchor.right - width;
  const maxLeft = Math.max(margin, viewport.width - margin - width);
  const left = Math.min(Math.max(preferredLeft, margin), maxLeft);

  const spaceAbove = Math.max(0, anchor.top - gap - margin);
  const spaceBelow = Math.max(0, viewport.height - anchor.bottom - gap - margin);
  const needed = Math.min(options.maxHeight, MIN_COMFORTABLE);
  let side = options.side;
  if (side === 'up' && spaceAbove < needed && spaceBelow > spaceAbove) side = 'down';
  else if (side === 'down' && spaceBelow < needed && spaceAbove > spaceBelow) side = 'up';

  const space = side === 'up' ? spaceAbove : spaceBelow;
  const maxHeight = Math.min(options.maxHeight, space);
  return side === 'up'
    ? { side, left, width, bottom: viewport.height - anchor.top + gap, maxHeight }
    : { side, left, width, top: anchor.bottom + gap, maxHeight };
}

export interface MobileSheetBounds {
  bottom: number;
  maxHeight: number;
}

/**
 * Computes bottom offset and max height for a mobile bottom sheet so it stays
 * above an open virtual keyboard (iOS visualViewport shrinkage vs Android content resize).
 */
export function computeMobileSheetBounds(
  innerHeight: number,
  viewport?: { height: number; offsetTop: number } | null,
): MobileSheetBounds {
  if (!viewport || viewport.height <= 0) {
    return { bottom: 0, maxHeight: Math.max(120, Math.floor(innerHeight * 0.85)) };
  }
  const bottom = Math.max(0, Math.round(innerHeight - (viewport.offsetTop + viewport.height)));
  const available = Math.max(120, Math.floor(viewport.height - 16));
  const keyboardOpen = viewport.height < innerHeight * 0.75;
  const maxHeight = keyboardOpen ? available : Math.min(available, Math.floor(viewport.height * 0.85));
  return { bottom, maxHeight };
}
