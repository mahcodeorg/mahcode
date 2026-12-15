/**
 * Keeps non-scrollable layout containers pinned at scroll offset 0.
 *
 * Browsers (WebKitGTK in particular) bring the caret into view by scrolling
 * every ancestor, including `overflow: hidden` boxes and the document itself.
 * A long paste into the composer can therefore shift the whole app shell up,
 * leaving a blank band the user cannot scroll back because the container has
 * no scrollbar. This guard undoes any such scroll as soon as it happens.
 */
export function isPinnedOverflow(value: string): boolean {
  return value === 'hidden' || value === 'clip';
}

interface Scrollable {
  scrollTop: number;
  scrollLeft: number;
}

type OverflowOf = (el: Scrollable) => { overflowX: string; overflowY: string };

/** Resets a scrolled container whose overflow forbids user scrolling. */
export function resetPinnedScroll(el: Scrollable, overflowOf: OverflowOf): void {
  if (el.scrollTop === 0 && el.scrollLeft === 0) return;
  const { overflowX, overflowY } = overflowOf(el);
  if (isPinnedOverflow(overflowY) && el.scrollTop !== 0) el.scrollTop = 0;
  if (isPinnedOverflow(overflowX) && el.scrollLeft !== 0) el.scrollLeft = 0;
}

export function installScrollGuard(target: Document = document): () => void {
  const overflowOf: OverflowOf = (el) => getComputedStyle(el as Element);
  const onScroll = (event: Event) => {
    const el = event.target;
    if (el === target || el === target.documentElement || el === target.body) {
      // The document never scrolls; the app shell owns all scrolling.
      const root = target.scrollingElement;
      if (root && (root.scrollTop !== 0 || root.scrollLeft !== 0)) {
        root.scrollTop = 0;
        root.scrollLeft = 0;
      }
      return;
    }
    if (el instanceof Element) resetPinnedScroll(el, overflowOf);
  };
  // Scroll events do not bubble; listen in the capture phase to see them all.
  target.addEventListener('scroll', onScroll, { capture: true, passive: true });
  return () => target.removeEventListener('scroll', onScroll, { capture: true });
}
