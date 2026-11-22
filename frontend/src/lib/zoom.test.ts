import { describe, expect, it } from 'vitest';
import { IDENTITY, MAX_SCALE, clampPan, panBy, toggleZoom, wheelFactor, zoomAt } from './zoom';

const size = { width: 400, height: 300 };

describe('lightbox zoom math', () => {
  it('keeps the point under the cursor fixed while zooming', () => {
    const point = { x: 100, y: -50 };
    const view = zoomAt(IDENTITY, point, 2, size);
    // Image offset under the point before: (100, -50) at scale 1.
    // After: x + scale * q must still equal the point.
    expect(view.x + 2 * 100).toBeCloseTo(point.x);
    expect(view).toEqual({ scale: 2, x: -100, y: 50 });
  });

  it('clamps scale and resets the pan at scale 1', () => {
    expect(zoomAt(IDENTITY, { x: 0, y: 0 }, 100, size).scale).toBe(MAX_SCALE);
    expect(zoomAt({ scale: 3, x: 50, y: 20 }, { x: 0, y: 0 }, 0.5, size)).toEqual(IDENTITY);
  });

  it('does not let the image be dragged past its edges', () => {
    const view = panBy({ scale: 2, x: 0, y: 0 }, 1000, -1000, size);
    expect(view).toEqual({ scale: 2, x: 200, y: -150 });
    expect(clampPan({ scale: 1, x: 30, y: 30 }, size)).toEqual(IDENTITY);
  });

  it('double-tap zooms in at the tap and back out', () => {
    const zoomed = toggleZoom(IDENTITY, { x: 40, y: 0 }, size);
    expect(zoomed.scale).toBe(2.5);
    expect(toggleZoom(zoomed, { x: 0, y: 0 }, size)).toEqual(IDENTITY);
  });

  it('wheel up zooms in, pinch is more sensitive', () => {
    expect(wheelFactor(-100, false)).toBeGreaterThan(1);
    expect(wheelFactor(100, false)).toBeLessThan(1);
    expect(wheelFactor(-10, true)).toBeGreaterThan(wheelFactor(-10, false));
  });
});
