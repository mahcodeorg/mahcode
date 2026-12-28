/**
 * Scroll anchoring by hand (WebKit has no `overflow-anchor`). An anchor keeps
 * where on-screen content sat in the *content*, which native scrolling does not
 * change, so holding it never takes back distance the reader scrolled.
 */
export interface ScrollAnchor {
  /** Outermost first; an inner node may be re-rendered while an outer one stays. */
  nodes: { el: Element; top: number }[];
  scrollHeight: number;
}

/** Marks chrome that stays at a turn's top while older content is added under it. */
export const ANCHOR_SKIP = 'data-scroll-skip';

function contentTop(scroller: HTMLElement, el: Element): number {
  return el.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
}

/**
 * Descends from `root` to the innermost first visible element: a container's
 * top does not move when something is added inside it.
 */
export function captureAnchor(scroller: HTMLElement, root: Element | null): ScrollAnchor {
  const nodes: ScrollAnchor['nodes'] = [];
  const viewTop = scroller.getBoundingClientRect().top;
  let parent = root;
  while (parent) {
    let next: Element | null = null;
    for (const child of parent.children) {
      if (child.hasAttribute(ANCHOR_SKIP)) continue;
      const rect = child.getBoundingClientRect();
      if (rect.height <= 0 || rect.bottom <= viewTop + 1) continue;
      nodes.push({ el: child, top: contentTop(scroller, child) });
      next = child;
      break;
    }
    parent = next;
  }
  return { nodes, scrollHeight: scroller.scrollHeight };
}

/** How far the anchored content has moved since capture; null if it is all gone. */
export function anchorShift(scroller: HTMLElement, anchor: ScrollAnchor): number | null {
  for (let i = anchor.nodes.length - 1; i >= 0; i--) {
    const { el, top } = anchor.nodes[i]!;
    if (el.isConnected && el.getBoundingClientRect().height > 0) return contentTop(scroller, el) - top;
  }
  return null;
}
