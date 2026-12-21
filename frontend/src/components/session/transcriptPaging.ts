/** Pure paging decisions for the transcript scroller (kept DOM-free so they are unit-testable). */

/** Slack, in px, below which the transcript counts as not filling the viewport. */
const FILL_SLACK = 120;

/**
 * Auto-fill older history when the loaded content does not fill the viewport. A request is only
 * repeated if the content grew since the previous one; pages that fold into the same collapsed
 * turn leave the height unchanged and must not chain forever.
 */
export function shouldAutoFill(opts: {
  loaded: boolean;
  hasMoreHistory: boolean;
  loadingOlder: boolean;
  scrollHeight: number;
  clientHeight: number;
  lastRequestedHeight: number;
}): boolean {
  if (!opts.loaded || !opts.hasMoreHistory || opts.loadingOlder) return false;
  if (opts.scrollHeight > opts.clientHeight + FILL_SLACK) return false;
  return opts.scrollHeight > opts.lastRequestedHeight;
}

/**
 * Trim old items once the user is back at the bottom of a long transcript. Never while an older
 * page is loading, and only when the content really overflows, so trim -> auto-load -> trim
 * cannot cycle on a short viewport.
 */
export function shouldTrim(opts: {
  nearBottom: boolean;
  loadingOlder: boolean;
  itemCount: number;
  scrollHeight: number;
  clientHeight: number;
}): boolean {
  if (!opts.nearBottom || opts.loadingOlder || opts.itemCount <= 60) return false;
  return opts.scrollHeight > opts.clientHeight * 2 + FILL_SLACK;
}
