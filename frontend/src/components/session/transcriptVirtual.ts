/** Pure, DOM-free virtualization math for the transcript turn list. */

export const VIRTUALIZE_THRESHOLD = 12;
export const DEFAULT_TURN_HEIGHT = 140;
/** Matches Tailwind `space-y-5` (1.25rem = 20px). */
export const TURN_GAP_PX = 20;
/** Enough for images in a mounting turn to load before a fast reader reaches it. */
export const OVERSCAN_PX = 1600;

export interface VirtualWindow {
  virtualized: boolean;
  startIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
  totalHeightPx: number;
}

export function computeVirtualWindow(opts: {
  turnIds: readonly string[];
  heights: ReadonlyMap<string, number>;
  scrollTop: number;
  viewportHeight: number;
  listOffsetTop: number;
  stickToBottom: boolean;
  overscanPx?: number;
  defaultHeight?: number;
  gapPx?: number;
}): VirtualWindow {
  const { turnIds, heights, scrollTop, viewportHeight, listOffsetTop, stickToBottom } = opts;
  const count = turnIds.length;
  if (count === 0) {
    return {
      virtualized: false,
      startIndex: 0,
      endIndex: -1,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      totalHeightPx: 0,
    };
  }

  const overscanPx = opts.overscanPx ?? OVERSCAN_PX;
  const defaultHeight = opts.defaultHeight ?? DEFAULT_TURN_HEIGHT;
  const gapPx = opts.gapPx ?? TURN_GAP_PX;

  const heightOf = (index: number): number => {
    const measured = heights.get(turnIds[index]!);
    return measured !== undefined && measured >= 0 ? measured : defaultHeight;
  };

  if (count <= VIRTUALIZE_THRESHOLD || viewportHeight <= 0) {
    let totalHeightPx = 0;
    for (let i = 0; i < count; i++) {
      totalHeightPx += heightOf(i);
      if (i > 0) totalHeightPx += gapPx;
    }
    return {
      virtualized: false,
      startIndex: 0,
      endIndex: count - 1,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      totalHeightPx,
    };
  }

  const relTop = Math.max(0, scrollTop - listOffsetTop);
  const windowTop = Math.max(0, relTop - overscanPx);
  const windowBottom = relTop + viewportHeight + overscanPx;

  let offset = 0;
  let startIndex = -1;
  let endIndex = -1;
  let topSpacerPx = 0;
  let endBottom = 0;

  for (let i = 0; i < count; i++) {
    const top = offset;
    const bottom = top + heightOf(i);

    if (startIndex === -1 && bottom >= windowTop) {
      startIndex = i;
      topSpacerPx = top;
    }
    if (top <= windowBottom) {
      endIndex = i;
      endBottom = bottom;
    }

    offset = i < count - 1 ? bottom + gapPx : bottom;
  }

  const totalHeightPx = offset;

  if (startIndex === -1) {
    startIndex = count - 1;
    topSpacerPx = Math.max(0, totalHeightPx - heightOf(count - 1));
  }

  if (stickToBottom || endIndex === -1) {
    endIndex = count - 1;
    endBottom = totalHeightPx;
  }

  if (startIndex > endIndex) {
    startIndex = endIndex;
    topSpacerPx = Math.max(0, endBottom - heightOf(endIndex));
  }

  const bottomSpacerPx = endIndex < count - 1 ? Math.max(0, totalHeightPx - endBottom) : 0;

  return {
    virtualized: true,
    startIndex,
    endIndex,
    topSpacerPx,
    bottomSpacerPx,
    totalHeightPx,
  };
}

export function findPrependCount(prevFirstTurnId: string | null, nextTurnIds: readonly string[]): number {
  if (!prevFirstTurnId || nextTurnIds.length === 0) return 0;
  const idx = nextTurnIds.indexOf(prevFirstTurnId);
  return idx > 0 ? idx : 0;
}

export function shiftWindowForPrepend(
  window: VirtualWindow,
  turnIds: readonly string[],
  prependCount: number,
  heights: ReadonlyMap<string, number>,
  defaultHeight = DEFAULT_TURN_HEIGHT,
  gapPx = TURN_GAP_PX,
): VirtualWindow {
  if (!window.virtualized || prependCount <= 0 || turnIds.length === 0) return window;
  let addedHeight = 0;
  const limit = Math.min(prependCount, turnIds.length);
  for (let i = 0; i < limit; i++) {
    const measured = heights.get(turnIds[i]!);
    addedHeight += (measured !== undefined && measured >= 0 ? measured : defaultHeight) + gapPx;
  }
  const maxIndex = Math.max(0, turnIds.length - 1);
  const startIndex = Math.min(window.startIndex + prependCount, maxIndex);
  const endIndex = Math.max(startIndex, Math.min(window.endIndex + prependCount, maxIndex));
  return {
    ...window,
    startIndex,
    endIndex,
    topSpacerPx: window.topSpacerPx + addedHeight,
    totalHeightPx: window.totalHeightPx + addedHeight,
  };
}

export function pruneHeightCache(heights: Map<string, number>, activeIds: readonly string[]): void {
  if (heights.size === 0) return;
  const active = new Set(activeIds);
  for (const id of heights.keys()) {
    if (!active.has(id)) heights.delete(id);
  }
}
