// Keeps what the reader is looking at in place when entries are inserted above it.

import { useCallback, useLayoutEffect, useRef, type RefObject } from 'react';

function scrollParent(element: HTMLElement): HTMLElement | null {
  for (let node = element.parentElement; node; node = node.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(node).overflowY)) return node;
  }
  return null;
}

/**
 * Call `hold` before replacing the rows of `list` (each marked `data-hold`);
 * the first visible one is put back where it was after the next render.
 */
export function useScrollHold(list: RefObject<HTMLElement | null>): () => void {
  const held = useRef<{ box: HTMLElement; row: Element; top: number } | null>(null);
  const hold = useCallback(() => {
    held.current = null;
    const box = list.current && scrollParent(list.current);
    // At the very top, new entries should simply show.
    if (!box || box.scrollTop <= 0) return;
    const edge = box.getBoundingClientRect().top;
    const row = [...list.current!.querySelectorAll('[data-hold]')].find((r) => r.getBoundingClientRect().bottom > edge);
    if (row) held.current = { box, row, top: row.getBoundingClientRect().top };
  }, [list]);
  useLayoutEffect(() => {
    const at = held.current;
    held.current = null;
    // Measured after the browser's own scroll anchoring, so nothing moves twice.
    if (at?.row.isConnected) at.box.scrollTop += at.row.getBoundingClientRect().top - at.top;
  });
  return hold;
}
