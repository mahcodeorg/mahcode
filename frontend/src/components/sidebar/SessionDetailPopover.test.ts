import { describe, expect, it } from 'vitest';
import { placeDetailPanel } from './SessionDetailPopover';

const viewport = { width: 1200, height: 800 };

describe('placeDetailPanel', () => {
  it('sits to the right of the row, top-aligned', () => {
    expect(placeDetailPanel({ top: 100, left: 0, right: 320 }, { width: 288, height: 240 }, viewport)).toEqual({
      left: 328,
      top: 100,
    });
  });

  it('clamps vertically to the viewport', () => {
    expect(placeDetailPanel({ top: 760, left: 0, right: 320 }, { width: 288, height: 240 }, viewport).top).toBe(552);
  });

  it('flips to the left when there is no room on the right', () => {
    expect(placeDetailPanel({ top: 10, left: 600, right: 900 }, { width: 288, height: 100 }, { width: 1000, height: 800 }).left).toBe(304);
  });
});
