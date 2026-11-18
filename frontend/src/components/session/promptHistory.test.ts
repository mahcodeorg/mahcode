import { describe, expect, it } from 'vitest';
import { stepHistoryDown, stepHistoryUp, type HistoryNavState } from './promptHistory';

describe('promptHistory navigation', () => {
  const history = ['first', 'second'];

  it('rewinds on Up, saves unsent draft, and restores it on Down past the end', () => {
    let nav: HistoryNavState = { index: null, draft: '' };

    const up1 = stepHistoryUp(history, nav, 'wip');
    expect(up1?.nextText).toBe('second');
    nav = up1!.nextNav;

    const up2 = stepHistoryUp(history, nav, up1!.nextText);
    expect(up2?.nextText).toBe('first');
    nav = up2!.nextNav;

    const down1 = stepHistoryDown(history, nav);
    expect(down1?.nextText).toBe('second');
    nav = down1!.nextNav;

    const down2 = stepHistoryDown(history, nav);
    expect(down2?.nextText).toBe('wip');
    expect(down2?.nextNav.index).toBeNull();
  });

  it('returns null on empty history', () => {
    expect(stepHistoryUp([], { index: null, draft: '' }, '')).toBeNull();
    expect(stepHistoryDown([], { index: null, draft: '' })).toBeNull();
  });
});
