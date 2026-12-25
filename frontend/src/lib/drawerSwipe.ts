// Pure decisions for swiping a left-hand drawer open and closed. DOM-free so
// the gesture rules are unit-testable.

import { SWIPE_SLOP_PX } from './swipeDismiss';

/** Share of the drawer that must be pulled past for a slow release to commit. */
export const DRAWER_COMMIT_FRACTION = 0.4;
/** A flick faster than this (px/ms) commits regardless of distance. */
export const DRAWER_FLICK_VELOCITY = 0.4;
/**
 * An opening swipe may start this far across the screen. Wider than the very
 * edge on purpose: Android's back gesture owns the outermost strip.
 */
export const DRAWER_OPEN_ZONE = 0.5;

export type DrawerIntent = 'pending' | 'drag' | 'other';

/** `direction` is +1 for an opening (rightward) swipe, -1 for a closing one. */
export function drawerIntent(dx: number, dy: number, direction: 1 | -1): DrawerIntent {
  if (Math.hypot(dx, dy) < SWIPE_SLOP_PX) return 'pending';
  return dx * direction > 0 && Math.abs(dx) > Math.abs(dy) * 1.2 ? 'drag' : 'other';
}

/** `travel` and `velocity` are measured in the swipe's own direction. */
export function drawerCommits(travel: number, velocity: number, width: number): boolean {
  if (velocity <= -DRAWER_FLICK_VELOCITY) return false;
  if (velocity >= DRAWER_FLICK_VELOCITY && travel > SWIPE_SLOP_PX) return true;
  return travel >= width * DRAWER_COMMIT_FRACTION;
}
