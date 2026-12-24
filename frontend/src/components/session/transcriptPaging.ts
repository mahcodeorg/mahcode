/** Pure paging decisions for the transcript scroller (kept DOM-free so they are unit-testable). */

/** Slack, in px, below which the transcript counts as not filling the viewport. */
const FILL_SLACK = 120;

/** Max consecutive auto-fill requests allowed when scrollHeight does not grow. */
export const MAX_UNCHANGED_AUTO_FILL_PAGES = 5;

/**
 * Auto-fill older history when the loaded content does not fill the viewport.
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
  if (opts.scrollHeight > opts.clientHeight + FILL_SLACK) return false;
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
