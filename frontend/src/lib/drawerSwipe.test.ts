import { describe, expect, it } from 'vitest';
import { drawerCommits, drawerIntent } from './drawerSwipe';

describe('drawer swipe', () => {
  it('claims only a mostly sideways drag in the right direction', () => {
    expect(drawerIntent(3, 3, 1)).toBe('pending');
    expect(drawerIntent(20, 5, 1)).toBe('drag');
    expect(drawerIntent(-20, 5, -1)).toBe('drag');
    expect(drawerIntent(-20, 5, 1)).toBe('other');
    expect(drawerIntent(15, 30, 1)).toBe('other');
  });

  it('commits past the threshold or on a flick, and not when flicked back', () => {
    expect(drawerCommits(100, 0, 300)).toBe(false);
    expect(drawerCommits(130, 0, 300)).toBe(true);
    expect(drawerCommits(40, 0.6, 300)).toBe(true);
    expect(drawerCommits(250, -0.6, 300)).toBe(false);
  });
});
