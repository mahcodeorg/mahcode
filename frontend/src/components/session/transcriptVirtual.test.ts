import { describe, expect, it } from 'vitest';
import {
  computeVirtualWindow,
  DEFAULT_TURN_HEIGHT,
  findPrependCount,
  OVERSCAN_PX,
  pruneHeightCache,
  shiftWindowForPrepend,
  TURN_GAP_PX,
  VIRTUALIZE_THRESHOLD,
} from './transcriptVirtual';

function makeIds(count: number, prefix = 't'): string[] {
  return Array.from({ length: count }, (_, i) => `${prefix}-${i}`);
}

function mountedHeight(
  ids: readonly string[],
  heights: ReadonlyMap<string, number>,
  startIndex: number,
  endIndex: number,
  defaultHeight = DEFAULT_TURN_HEIGHT,
  gapPx = TURN_GAP_PX,
): number {
  if (endIndex < startIndex) return 0;
  let total = 0;
  for (let i = startIndex; i <= endIndex; i++) {
    total += heights.get(ids[i]!) ?? defaultHeight;
    if (i > startIndex) total += gapPx;
  }
  return total;
}

describe('computeVirtualWindow', () => {
  it('handles an empty list', () => {
    expect(
      computeVirtualWindow({
        turnIds: [],
        heights: new Map(),
        scrollTop: 0,
        viewportHeight: 800,
        listOffsetTop: 0,
        stickToBottom: false,
      }),
    ).toEqual({
      virtualized: false,
      startIndex: 0,
      endIndex: -1,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      totalHeightPx: 0,
    });
  });

  it('disables virtualization at or below VIRTUALIZE_THRESHOLD', () => {
    const ids = makeIds(VIRTUALIZE_THRESHOLD);
    const win = computeVirtualWindow({
      turnIds: ids,
      heights: new Map(),
      scrollTop: 500,
      viewportHeight: 600,
      listOffsetTop: 24,
      stickToBottom: false,
    });
    expect(win.virtualized).toBe(false);
    expect(win.startIndex).toBe(0);
    expect(win.endIndex).toBe(VIRTUALIZE_THRESHOLD - 1);
    expect(win.topSpacerPx).toBe(0);
    expect(win.bottomSpacerPx).toBe(0);
    expect(win.totalHeightPx).toBe(
      VIRTUALIZE_THRESHOLD * DEFAULT_TURN_HEIGHT + (VIRTUALIZE_THRESHOLD - 1) * TURN_GAP_PX,
    );
  });

  it('disables virtualization when viewportHeight <= 0 (SSR / unmeasured)', () => {
    const ids = makeIds(50);
    const win = computeVirtualWindow({
      turnIds: ids,
      heights: new Map(),
      scrollTop: 1000,
      viewportHeight: 0,
      listOffsetTop: 0,
      stickToBottom: false,
    });
    expect(win.virtualized).toBe(false);
    expect(win.startIndex).toBe(0);
    expect(win.endIndex).toBe(49);
    expect(win.topSpacerPx).toBe(0);
    expect(win.bottomSpacerPx).toBe(0);
  });

  it('virtualizes a 200-turn list accurately at top, middle, and bottom', () => {
    const ids = makeIds(200);
    const heights = new Map<string, number>();
    const stride = DEFAULT_TURN_HEIGHT + TURN_GAP_PX;
    const expectedTotal = 200 * DEFAULT_TURN_HEIGHT + 199 * TURN_GAP_PX;

    const top = computeVirtualWindow({
      turnIds: ids,
      heights,
      scrollTop: 0,
      viewportHeight: 800,
      listOffsetTop: 24,
      stickToBottom: false,
    });
    expect(top.virtualized).toBe(true);
    expect(top.startIndex).toBe(0);
    expect(top.topSpacerPx).toBe(0);
    expect(top.endIndex).toBeLessThan(20);
    expect(top.bottomSpacerPx).toBeGreaterThan(0);
    expect(top.topSpacerPx + mountedHeight(ids, heights, top.startIndex, top.endIndex) + top.bottomSpacerPx).toBe(
      expectedTotal,
    );

    const middleScrollTop = 100 * stride;
    const middle = computeVirtualWindow({
      turnIds: ids,
      heights,
      scrollTop: middleScrollTop,
      viewportHeight: 800,
      listOffsetTop: 24,
      stickToBottom: false,
    });
    expect(middle.virtualized).toBe(true);
    expect(middle.startIndex).toBeGreaterThan(80);
    expect(middle.endIndex).toBeLessThan(120);
    expect(middle.topSpacerPx).toBeGreaterThan(0);
    expect(middle.bottomSpacerPx).toBeGreaterThan(0);
    expect(
      middle.topSpacerPx + mountedHeight(ids, heights, middle.startIndex, middle.endIndex) + middle.bottomSpacerPx,
    ).toBe(expectedTotal);

    const bottom = computeVirtualWindow({
      turnIds: ids,
      heights,
      scrollTop: expectedTotal,
      viewportHeight: 800,
      listOffsetTop: 24,
      stickToBottom: false,
    });
    expect(bottom.virtualized).toBe(true);
    expect(bottom.endIndex).toBe(199);
    expect(bottom.bottomSpacerPx).toBe(0);
    expect(bottom.startIndex).toBeGreaterThan(170);
    expect(
      bottom.topSpacerPx + mountedHeight(ids, heights, bottom.startIndex, bottom.endIndex) + bottom.bottomSpacerPx,
    ).toBe(expectedTotal);
  });

  it('respects variable measured heights in total and spacer accounting', () => {
    const ids = makeIds(40);
    const heights = new Map<string, number>();
    let expectedTotal = 0;
    for (let i = 0; i < ids.length; i++) {
      const h = i % 3 === 0 ? 40 : i % 3 === 1 ? 320 : 120;
      heights.set(ids[i]!, h);
      expectedTotal += h + (i > 0 ? TURN_GAP_PX : 0);
    }

    const win = computeVirtualWindow({
      turnIds: ids,
      heights,
      scrollTop: 2400,
      viewportHeight: 700,
      listOffsetTop: 40,
      stickToBottom: false,
      overscanPx: 300,
    });

    expect(win.virtualized).toBe(true);
    expect(win.totalHeightPx).toBe(expectedTotal);
    expect(win.topSpacerPx + mountedHeight(ids, heights, win.startIndex, win.endIndex) + win.bottomSpacerPx).toBe(
      expectedTotal,
    );
  });

  it('always mounts the last turn when stickToBottom is true', () => {
    const ids = makeIds(100);
    const win = computeVirtualWindow({
      turnIds: ids,
      heights: new Map(),
      scrollTop: 0,
      viewportHeight: 600,
      listOffsetTop: 0,
      stickToBottom: true,
    });
    expect(win.virtualized).toBe(true);
    expect(win.endIndex).toBe(99);
    expect(win.bottomSpacerPx).toBe(0);
  });

  it('preserves total height accounting when older turns are prepended while scrolled in the middle', () => {
    const initialIds = makeIds(100, 'new');
    const heights = new Map<string, number>();
    heights.set('new-50', 260);
    heights.set('new-51', 180);

    const before = computeVirtualWindow({
      turnIds: initialIds,
      heights,
      scrollTop: 50 * (DEFAULT_TURN_HEIGHT + TURN_GAP_PX),
      viewportHeight: 800,
      listOffsetTop: 0,
      stickToBottom: false,
      overscanPx: OVERSCAN_PX,
    });

    const prependedIds = [...makeIds(20, 'old'), ...initialIds];
    const shiftedScrollTop = 70 * (DEFAULT_TURN_HEIGHT + TURN_GAP_PX);
    const after = computeVirtualWindow({
      turnIds: prependedIds,
      heights,
      scrollTop: shiftedScrollTop,
      viewportHeight: 800,
      listOffsetTop: 0,
      stickToBottom: false,
      overscanPx: OVERSCAN_PX,
    });

    expect(after.totalHeightPx - before.totalHeightPx).toBe(20 * (DEFAULT_TURN_HEIGHT + TURN_GAP_PX));
    expect(
      after.topSpacerPx + mountedHeight(prependedIds, heights, after.startIndex, after.endIndex) + after.bottomSpacerPx,
    ).toBe(after.totalHeightPx);
  });
});

describe('pruneHeightCache', () => {
  it('removes stale turn IDs while keeping active ones', () => {
    const heights = new Map<string, number>([
      ['a', 100],
      ['b', 200],
      ['c', 300],
    ]);
    pruneHeightCache(heights, ['b', 'd']);
    expect(Array.from(heights.entries())).toEqual([['b', 200]]);
  });

  it('is a no-op for an empty cache', () => {
    const heights = new Map<string, number>();
    pruneHeightCache(heights, ['a', 'b']);
    expect(heights.size).toBe(0);
  });
});

describe('findPrependCount & shiftWindowForPrepend', () => {
  it('detects how many older turns were prepended before prevFirstTurnId', () => {
    expect(findPrependCount(null, ['a', 'b'])).toBe(0);
    expect(findPrependCount('a', [])).toBe(0);
    expect(findPrependCount('a', ['a', 'b'])).toBe(0);
    expect(findPrependCount('missing', ['a', 'b'])).toBe(0);
    expect(findPrependCount('new-0', ['old-0', 'old-1', 'old-2', 'new-0', 'new-1'])).toBe(3);
  });

  it('shifts startIndex, endIndex, topSpacerPx, and totalHeightPx synchronously on prepend', () => {
    const initialIds = makeIds(40, 'new');
    const heights = new Map<string, number>([['old-1', 260]]);
    const before = computeVirtualWindow({
      turnIds: initialIds,
      heights,
      scrollTop: 20 * (DEFAULT_TURN_HEIGHT + TURN_GAP_PX),
      viewportHeight: 800,
      listOffsetTop: 0,
      stickToBottom: false,
      overscanPx: 300,
    });

    const prependedIds = [...makeIds(5, 'old'), ...initialIds];
    const shifted = shiftWindowForPrepend(before, prependedIds, 5, heights);
    const expectedAdded = 4 * (DEFAULT_TURN_HEIGHT + TURN_GAP_PX) + (260 + TURN_GAP_PX);

    expect(shifted.virtualized).toBe(true);
    expect(shifted.startIndex).toBe(before.startIndex + 5);
    expect(shifted.endIndex).toBe(before.endIndex + 5);
    expect(shifted.topSpacerPx).toBe(before.topSpacerPx + expectedAdded);
    expect(shifted.bottomSpacerPx).toBe(before.bottomSpacerPx);
    expect(shifted.totalHeightPx).toBe(before.totalHeightPx + expectedAdded);
    expect(prependedIds.slice(shifted.startIndex, shifted.endIndex + 1)).toEqual(
      initialIds.slice(before.startIndex, before.endIndex + 1),
    );
  });

  it('leaves non-virtualized windows and zero-count prepends unchanged', () => {
    const ids = makeIds(5);
    const nonVirt = computeVirtualWindow({
      turnIds: ids,
      heights: new Map(),
      scrollTop: 0,
      viewportHeight: 800,
      listOffsetTop: 0,
      stickToBottom: false,
    });
    expect(shiftWindowForPrepend(nonVirt, [...makeIds(3, 'old'), ...ids], 3, new Map())).toBe(nonVirt);

    const virt = computeVirtualWindow({
      turnIds: makeIds(30),
      heights: new Map(),
      scrollTop: 500,
      viewportHeight: 800,
      listOffsetTop: 0,
      stickToBottom: false,
    });
    expect(shiftWindowForPrepend(virt, makeIds(30), 0, new Map())).toBe(virt);
  });
});
