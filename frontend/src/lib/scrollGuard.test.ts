import { describe, expect, it } from 'vitest';
import { isPinnedOverflow, resetPinnedScroll } from './scrollGuard';

const overflow = (value: string) => () => ({ overflowX: value, overflowY: value });

describe('scrollGuard', () => {
  it('treats hidden and clip as pinned', () => {
    expect(isPinnedOverflow('hidden')).toBe(true);
    expect(isPinnedOverflow('clip')).toBe(true);
    expect(isPinnedOverflow('auto')).toBe(false);
    expect(isPinnedOverflow('scroll')).toBe(false);
    expect(isPinnedOverflow('visible')).toBe(false);
  });

  it('resets a scrolled overflow-hidden container', () => {
    const shell = { scrollTop: 745, scrollLeft: 12 };
    resetPinnedScroll(shell, overflow('hidden'));
    expect(shell).toEqual({ scrollTop: 0, scrollLeft: 0 });
  });

  it('leaves a user-scrollable container alone', () => {
    const transcript = { scrollTop: 745, scrollLeft: 0 };
    resetPinnedScroll(transcript, overflow('auto'));
    expect(transcript.scrollTop).toBe(745);
  });

  it('only resets the pinned axis', () => {
    const el = { scrollTop: 300, scrollLeft: 40 };
    resetPinnedScroll(el, () => ({ overflowX: 'auto', overflowY: 'hidden' }));
    expect(el).toEqual({ scrollTop: 0, scrollLeft: 40 });
  });

  it('skips the style lookup when nothing is scrolled', () => {
    let calls = 0;
    resetPinnedScroll({ scrollTop: 0, scrollLeft: 0 }, () => {
      calls += 1;
      return { overflowX: 'hidden', overflowY: 'hidden' };
    });
    expect(calls).toBe(0);
  });
});
