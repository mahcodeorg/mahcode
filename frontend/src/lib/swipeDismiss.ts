// Pure decisions for swipe-down-to-dismiss on mobile bottom sheets. DOM-free
// so the gesture rules are unit-testable.

/** Finger travel (px) before the gesture commits to a direction. */
export const SWIPE_SLOP_PX = 8;
/** Release past this fraction of the sheet height closes it... */
export const DISMISS_FRACTION = 0.25;
/** ...capped at this distance (px) so tall sheets don't need a huge drag. */
export const DISMISS_MAX_PX = 140;
/** A downward flick faster than this (px/ms) closes regardless of distance. */
export const DISMISS_VELOCITY = 0.5;

export type SwipeIntent = 'pending' | 'drag' | 'scroll';

/**
 * Decides what a touch is doing once it has moved. A downward pull starts a
 * sheet drag only when the content under the finger is already scrolled to
 * the top; anything else is left to native scrolling.
 */
export function swipeIntent(dx: number, dy: number, atTop: boolean): SwipeIntent {
  if (Math.hypot(dx, dy) < SWIPE_SLOP_PX) return 'pending';
  if (dy > 0 && dy > Math.abs(dx) && atTop) return 'drag';
  return 'scroll';
}

/** Sheet offset while dragging: follows the finger downward, resists upward. */
export function dragOffset(dy: number): number {
  return dy > 0 ? dy : 0;
}

/** Whether releasing at `offset` with downward `velocity` (px/ms) dismisses. */
export function shouldDismiss(offset: number, velocity: number, sheetHeight: number): boolean {
  if (velocity >= DISMISS_VELOCITY && offset > SWIPE_SLOP_PX) return true;
  const threshold = Math.min(DISMISS_MAX_PX, Math.max(48, sheetHeight * DISMISS_FRACTION));
  return offset >= threshold;
}
