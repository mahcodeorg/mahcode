// What the sidebar swipe must leave alone. DOM-reading, but free of React.

/** Controls and surfaces that have their own use for a drag. */
const OWN_GESTURE = [
  'input',
  'textarea',
  'select',
  '[contenteditable="true"]',
  '[role="slider"]',
  '[role="dialog"]',
  '[role="menu"]',
  '[role="tablist"]',
  '[role="separator"]',
  '[data-no-drawer-swipe]',
].join(',');

/** Overlays on top of the open drawer; a swipe on them is not for the drawer. */
const OVERLAYS = '[role="dialog"],[role="menu"]';

/** Returns true when the touch belongs to something else. */
export type SwipeGuard = (target: EventTarget | null, area: HTMLElement, opening: boolean) => boolean;

export function hasTextSelection(): boolean {
  return (window.getSelection?.()?.toString() ?? '') !== '';
}

export const sidebarSwipeGuard: SwipeGuard = (target, area, opening) => {
  if (opening && hasTextSelection()) return true;
  let node = target instanceof Element ? (target as HTMLElement) : null;
  while (node && node !== area) {
    if (node.matches(opening ? OWN_GESTURE : OVERLAYS)) return true;
    const style = window.getComputedStyle(node);
    // `touch-none` marks surfaces driven by pointer events (terminal, sliders, avatar).
    if (opening && style.touchAction === 'none') return true;
    const room = node.scrollWidth - node.clientWidth;
    if (room > 1 && (style.overflowX === 'auto' || style.overflowX === 'scroll')) {
      // Opening: never, even at the start, so scrolling back and forth is safe.
      // Closing: only while the content can still move left under the finger.
      if (opening || node.scrollLeft < room - 1) return true;
    }
    node = node.parentElement;
  }
  return false;
};
