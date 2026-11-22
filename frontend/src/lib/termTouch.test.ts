import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  accumulateScroll,
  altScrollSequence,
  clampFontSize,
  DEFAULT_TOUCH_FONT,
  FONT_MAX,
  FONT_MIN,
  isKeyboardOpen,
  loadTouchFontSize,
  MOMENTUM_MAX_VELOCITY,
  momentumStep,
  pinchFontSize,
  pushSample,
  releaseVelocity,
  saveTouchFontSize,
  screenText,
  scrollPosition,
} from './termTouch';

afterEach(() => vi.unstubAllGlobals());

describe('accumulateScroll', () => {
  it('turns whole cell heights into lines and carries the remainder', () => {
    let r = accumulateScroll(0, 25, 10);
    expect(r.lines).toBe(2);
    expect(r.remainder).toBeCloseTo(0.5);
    r = accumulateScroll(r.remainder, 6, 10);
    expect(r.lines).toBe(1);
    expect(r.remainder).toBeCloseTo(0.1);
  });

  it('accumulates slow drags until they cross a line', () => {
    let rem = 0;
    let total = 0;
    for (let i = 0; i < 10; i++) {
      const r = accumulateScroll(rem, 3, 18);
      rem = r.remainder;
      total += r.lines;
    }
    expect(total).toBe(1); // 30px over 18px cells
  });

  it('scrolls up (negative) symmetrically', () => {
    const r = accumulateScroll(0, -25, 10);
    expect(r.lines).toBe(-2);
    expect(r.remainder).toBeCloseTo(-0.5);
  });

  it('ignores an unknown cell height', () => {
    expect(accumulateScroll(0.3, 50, 0)).toEqual({ lines: 0, remainder: 0.3 });
  });
});

describe('velocity tracking', () => {
  it('keeps only samples inside the window', () => {
    let s = pushSample([], { t: 0, y: 100 });
    s = pushSample(s, { t: 50, y: 90 });
    s = pushSample(s, { t: 160, y: 80 });
    expect(s).toEqual([{ t: 160, y: 80 }]);
  });

  it('measures px/ms, positive when the finger moves up', () => {
    const samples = [{ t: 0, y: 200 }, { t: 50, y: 150 }, { t: 100, y: 100 }];
    expect(releaseVelocity(samples, 100)).toBeCloseTo(1);
    expect(releaseVelocity(samples.map((x) => ({ ...x, y: 300 - x.y })), 100)).toBeCloseTo(-1);
  });

  it('is zero when the finger rested before lifting', () => {
    expect(releaseVelocity([{ t: 0, y: 200 }, { t: 20, y: 100 }], 400)).toBe(0);
  });

  it('caps wild flings', () => {
    expect(releaseVelocity([{ t: 0, y: 1000 }, { t: 1, y: 0 }], 1)).toBe(MOMENTUM_MAX_VELOCITY);
  });
});

describe('momentumStep', () => {
  it('decays velocity and travels in the same direction', () => {
    const step = momentumStep(2, 16);
    expect(step.velocity).toBeCloseTo(1.9);
    expect(step.distance).toBeGreaterThan(30);
    expect(momentumStep(-2, 16).distance).toBeLessThan(0);
  });

  it('eventually stops', () => {
    let v = 3;
    let frames = 0;
    while (v !== 0 && frames < 1000) {
      v = momentumStep(v, 16).velocity;
      frames++;
    }
    expect(v).toBe(0);
    expect(frames).toBeLessThan(200);
  });

  it('clamps a stalled frame', () => {
    expect(Math.abs(momentumStep(1, 5000).distance)).toBeLessThan(64);
  });
});

describe('altScrollSequence', () => {
  it('sends one arrow per line in the right direction', () => {
    expect(altScrollSequence(2, false)).toBe('\x1b[B\x1b[B');
    expect(altScrollSequence(-1, false)).toBe('\x1b[A');
    expect(altScrollSequence(-2, true)).toBe('\x1bOA\x1bOA');
    expect(altScrollSequence(0, false)).toBe('');
  });

  it('caps a burst', () => {
    expect(altScrollSequence(500, false).length).toBe(50 * 3);
  });
});

describe('scrollPosition', () => {
  it('reports top/bottom of the scrollback', () => {
    expect(scrollPosition(0, 0)).toEqual({ atTop: true, atBottom: true });
    expect(scrollPosition(0, 40)).toEqual({ atTop: true, atBottom: false });
    expect(scrollPosition(20, 40)).toEqual({ atTop: false, atBottom: false });
    expect(scrollPosition(40, 40)).toEqual({ atTop: false, atBottom: true });
  });
});

describe('font size', () => {
  it('clamps and rounds', () => {
    expect(clampFontSize(4)).toBe(FONT_MIN);
    expect(clampFontSize(99)).toBe(FONT_MAX);
    expect(clampFontSize(12.6)).toBe(13);
    expect(clampFontSize(Number.NaN)).toBe(DEFAULT_TOUCH_FONT);
  });

  it('scales with the pinch', () => {
    expect(pinchFontSize(12, 1.5)).toBe(18);
    expect(pinchFontSize(12, 0.5)).toBe(FONT_MIN);
    expect(pinchFontSize(12, 0)).toBe(12);
  });

  it('persists to localStorage', () => {
    const store = new Map<string, string>();
    vi.stubGlobal('window', {
      localStorage: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) },
    });
    expect(loadTouchFontSize()).toBe(DEFAULT_TOUCH_FONT);
    saveTouchFontSize(30);
    expect(loadTouchFontSize()).toBe(FONT_MAX);
  });

  it('falls back when storage is unavailable', () => {
    vi.stubGlobal('window', {});
    expect(loadTouchFontSize()).toBe(DEFAULT_TOUCH_FONT);
    expect(() => saveTouchFontSize(14)).not.toThrow();
  });
});

describe('isKeyboardOpen', () => {
  it('detects a large viewport shrink only', () => {
    expect(isKeyboardOpen(844, 844)).toBe(false);
    expect(isKeyboardOpen(800, 844)).toBe(false);
    expect(isKeyboardOpen(500, 844)).toBe(true);
    expect(isKeyboardOpen(500, 0)).toBe(false);
  });
});

describe('screenText', () => {
  it('trims trailing whitespace and blank trailing rows', () => {
    expect(screenText(['$ ls   ', 'a  b', '', '   '])).toBe('$ ls\na  b');
    expect(screenText(['', ''])).toBe('');
  });
});
