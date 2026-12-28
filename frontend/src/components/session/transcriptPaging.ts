/** Paging and wheel-pin helpers for the transcript scroller. */

/** Slack, in px, for telling a really overflowing transcript from a full one. */
const FILL_SLACK = 120;

/**
 * History prepared before the reader scrolls: a fast flick crosses one screen
 * sooner than a request started by it can answer.
 */
const AUTO_FILL_VIEWPORTS = 3;

/** Max consecutive auto-fill requests allowed when scrollHeight does not grow. */
export const MAX_UNCHANGED_AUTO_FILL_PAGES = 5;

/**
 * Auto-fill older history while the loaded content is under a few viewports.
 * Allows up to {@link MAX_UNCHANGED_AUTO_FILL_PAGES} consecutive pages that leave
 * the height unchanged (e.g. multi-tool turns folding into a single collapsed row)
 * before giving up, and resets once the content grows.
 */
export function shouldAutoFill(opts: {
  loaded: boolean;
  hasMoreHistory: boolean;
  loadingOlder: boolean;
  scrollHeight: number;
  clientHeight: number;
  lastRequestedHeight: number;
  unchangedPages: number;
}): boolean {
  if (!opts.loaded || !opts.hasMoreHistory || opts.loadingOlder) return false;
  if (opts.scrollHeight >= opts.clientHeight * AUTO_FILL_VIEWPORTS) return false;
  if (opts.scrollHeight > opts.lastRequestedHeight) return true;
  return opts.unchangedPages < MAX_UNCHANGED_AUTO_FILL_PAGES;
}

/**
 * Trim old items only when the user genuinely returns to the bottom after having
 * scrolled away. Never trims when already near the bottom (programmatic scrolls,
 * auto-fill, expanding a turn), while an older page is loading, or when the
 * content does not really overflow.
 */
export function shouldTrim(opts: {
  wasNearBottom: boolean;
  nearBottom: boolean;
  loadingOlder: boolean;
  itemCount: number;
  scrollHeight: number;
  clientHeight: number;
}): boolean {
  if (opts.wasNearBottom || !opts.nearBottom || opts.loadingOlder || opts.itemCount <= 60) return false;
  return opts.scrollHeight > opts.clientHeight * 2 + FILL_SLACK;
}

/** Whether an upward wheel gesture on the transcript scroller should unpin from bottom. */
export function shouldUnpinOnWheel(
  deltaY: number,
  target: EventTarget | null,
  scroller: HTMLElement,
): boolean {
  if (deltaY >= 0 || scroller.scrollHeight <= scroller.clientHeight || scroller.scrollTop <= 0) {
    return false;
  }
  let node: Element | null = target instanceof Element ? target : target instanceof Node ? target.parentElement : null;
  while (node && node !== scroller) {
    if (node.scrollHeight > node.clientHeight && node.scrollTop > 0) {
      const overflowY = getComputedStyle(node).overflowY;
      if (overflowY === 'auto' || overflowY === 'scroll') return false;
    }
    node = node.parentElement;
  }
  return true;
}
