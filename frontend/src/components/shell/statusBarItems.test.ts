import { describe, expect, it } from 'vitest';
import { isItemVisible, toggleItem } from './statusBarItems';

describe('status bar item visibility prefs', () => {
  it('shows everything when nothing is hidden or the pref is absent', () => {
    expect(isItemVisible(undefined, 'quota')).toBe(true);
    expect(isItemVisible([], 'quota')).toBe(true);
  });

  it('hides and re-shows an item', () => {
    const hidden = toggleItem([], 'quota');
    expect(hidden).toEqual(['quota']);
    expect(isItemVisible(hidden, 'quota')).toBe(false);
    expect(isItemVisible(hidden, 'relay')).toBe(true);
    expect(toggleItem(hidden, 'quota')).toEqual([]);
  });

  it('ignores unknown ids', () => {
    expect(toggleItem(['bogus'], 'nope')).toEqual([]);
  });
});
