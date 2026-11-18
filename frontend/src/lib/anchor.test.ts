import { describe, expect, it } from 'vitest';
import { computeMobileSheetBounds, placeAnchored } from './anchor';

const viewport = { width: 1280, height: 800 };

describe('placeAnchored', () => {
  it('opens downward aligned to the trigger end, clamped inside the right edge', () => {
    const anchor = { top: 10, bottom: 46, left: 1180, right: 1276 };
    const p = placeAnchored(anchor, viewport, { side: 'down', align: 'end', width: 320, maxHeight: 420 });
    expect(p.side).toBe('down');
    expect(p.top).toBe(54);
    expect(p.bottom).toBeUndefined();
    expect(p.left + p.width).toBeLessThanOrEqual(viewport.width - 8);
    expect(p.maxHeight).toBe(420);
  });

  it('opens upward from a composer anchored near the bottom', () => {
    const anchor = { top: 740, bottom: 776, left: 300, right: 420 };
    const p = placeAnchored(anchor, viewport, { side: 'up', align: 'start', width: 320, maxHeight: 420 });
    expect(p.side).toBe('up');
    expect(p.left).toBe(300);
    expect(p.bottom).toBe(800 - 740 + 8);
    expect(p.top).toBeUndefined();
    expect(p.maxHeight).toBe(420);
  });

  it('flips when the preferred side is cramped and the other is roomier', () => {
    const anchor = { top: 40, bottom: 76, left: 100, right: 200 };
    const p = placeAnchored(anchor, viewport, { side: 'up', align: 'start', width: 320, maxHeight: 420 });
    expect(p.side).toBe('down');
    expect(p.top).toBe(84);
  });

  it('caps height to available space and clamps the left edge', () => {
    const small = { width: 300, height: 400 };
    const anchor = { top: 200, bottom: 230, left: -50, right: 20 };
    const p = placeAnchored(anchor, small, { side: 'down', align: 'start', width: 320, maxHeight: 420 });
    expect(p.width).toBe(284);
    expect(p.left).toBe(8);
    // 154px below vs 184px above: both cramped, so it flips to the roomier side.
    expect(p.side).toBe('up');
    expect(p.maxHeight).toBe(184);
  });
});

describe('computeMobileSheetBounds', () => {
  it('uses 85% of viewport height at bottom when keyboard is closed', () => {
    expect(computeMobileSheetBounds(844, { height: 844, offsetTop: 0 })).toEqual({
      bottom: 0,
      maxHeight: Math.floor(844 * 0.85),
    });
  });

  it('lifts sheet above an iOS virtual keyboard when visualViewport shrinks', () => {
    expect(computeMobileSheetBounds(844, { height: 480, offsetTop: 0 })).toEqual({
      bottom: 364,
      maxHeight: 464,
    });
  });

  it('accounts for visualViewport offsetTop when layout viewport scrolls', () => {
    expect(computeMobileSheetBounds(844, { height: 480, offsetTop: 100 })).toEqual({
      bottom: 264,
      maxHeight: 464,
    });
  });

  it('falls back to 85% of innerHeight when visualViewport is unavailable', () => {
    expect(computeMobileSheetBounds(800, null)).toEqual({
      bottom: 0,
      maxHeight: 680,
    });
  });
});
