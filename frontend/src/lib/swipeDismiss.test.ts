import { describe, expect, it } from 'vitest';
import { DISMISS_MAX_PX, dragOffset, shouldDismiss, swipeIntent } from './swipeDismiss';

describe('swipe to dismiss', () => {
  it('waits for the slop before committing', () => {
    expect(swipeIntent(2, 3, true)).toBe('pending');
  });

  it('drags only on a downward pull with the content at the top', () => {
    expect(swipeIntent(0, 20, true)).toBe('drag');
    expect(swipeIntent(0, 20, false)).toBe('scroll');
    expect(swipeIntent(0, -20, true)).toBe('scroll');
    expect(swipeIntent(30, 20, true)).toBe('scroll');
  });

  it('never lifts the sheet above its resting place', () => {
    expect(dragOffset(-40)).toBe(0);
    expect(dragOffset(55)).toBe(55);
  });

  it('dismisses past the distance threshold or on a fast flick', () => {
    expect(shouldDismiss(30, 0.1, 600)).toBe(false);
    expect(shouldDismiss(DISMISS_MAX_PX, 0, 2000)).toBe(true);
    expect(shouldDismiss(80, 0, 300)).toBe(true);
    expect(shouldDismiss(20, 0.9, 600)).toBe(true);
    expect(shouldDismiss(4, 2, 600)).toBe(false);
  });
});
