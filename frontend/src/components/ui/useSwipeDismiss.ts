import { useEffect, useRef, type RefObject } from 'react';
import { dragOffset, shouldDismiss, swipeIntent, type SwipeIntent } from '../../lib/swipeDismiss';

const SETTLE_MS = 200;

/** Nearest vertically scrollable element between `target` and `root` (inclusive). */
function scrollerFor(target: EventTarget | null, root: HTMLElement): HTMLElement | null {
  let node = target instanceof Element ? (target as HTMLElement) : null;
  while (node && root.contains(node)) {
    if (node.scrollHeight > node.clientHeight + 1) {
      const overflow = getComputedStyle(node).overflowY;
      if (overflow === 'auto' || overflow === 'scroll') return node;
    }
    if (node === root) break;
    node = node.parentElement;
  }
  return null;
}

/**
 * Swipe-down-to-dismiss for a bottom sheet. Pulling down while the content
 * under the finger is scrolled to the top drags the sheet; releasing far or
 * fast enough slides it away and calls `onClose`, otherwise it springs back.
 * `backdropRef` (optional) fades with the drag.
 */
export function useSwipeDismiss(
  panelRef: RefObject<HTMLElement | null>,
  onClose: () => void,
  { enabled = true, backdropRef }: { enabled?: boolean; backdropRef?: RefObject<HTMLElement | null> } = {},
) {
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    const panel = panelRef.current;
    if (!enabled || !panel) return;
    let start: { x: number; y: number; atTop: boolean } | null = null;
    let intent: SwipeIntent = 'pending';
    let offset = 0;
    let last = { t: 0, y: 0 };
    let velocity = 0;
    let closing = false;

    const apply = (px: number, animate: boolean) => {
      const transition = animate ? `transform ${SETTLE_MS}ms ease-out` : 'none';
      panel.style.transition = transition;
      panel.style.transform = px ? `translateY(${px}px)` : '';
      const backdrop = backdropRef?.current;
      if (backdrop) {
        backdrop.style.transition = animate ? `opacity ${SETTLE_MS}ms ease-out` : 'none';
        backdrop.style.opacity = px ? String(Math.max(0, 1 - px / Math.max(1, panel.offsetHeight))) : '';
      }
    };

    const onStart = (event: TouchEvent) => {
      if (closing || event.touches.length !== 1) {
        start = null;
        return;
      }
      const touch = event.touches[0]!;
      const scroller = scrollerFor(event.target, panel);
      start = { x: touch.clientX, y: touch.clientY, atTop: !scroller || scroller.scrollTop <= 0 };
      intent = 'pending';
      offset = 0;
      velocity = 0;
      last = { t: event.timeStamp, y: touch.clientY };
    };

    const onMove = (event: TouchEvent) => {
      if (!start || event.touches.length !== 1) return;
      const touch = event.touches[0]!;
      const dx = touch.clientX - start.x;
      const dy = touch.clientY - start.y;
      if (intent === 'pending') {
        // iOS ignores preventDefault once a native scroll has begun, so claim a
        // downward pull at the top from its very first move (also stops rubber-banding).
        if (start.atTop && dy > 0 && dy >= Math.abs(dx) && event.cancelable) event.preventDefault();
        intent = swipeIntent(dx, dy, start.atTop);
        if (intent === 'drag') {
          // Re-anchor so the sheet starts moving from where the drag committed.
          start = { ...start, y: touch.clientY };
          (document.activeElement as HTMLElement | null)?.blur?.();
        }
      }
      if (intent !== 'drag') return;
      event.preventDefault();
      const dt = event.timeStamp - last.t;
      if (dt > 0) velocity = (touch.clientY - last.y) / dt;
      last = { t: event.timeStamp, y: touch.clientY };
      offset = dragOffset(touch.clientY - start.y);
      apply(offset, false);
    };

    const onEnd = () => {
      if (!start) return;
      start = null;
      if (intent !== 'drag') return;
      if (shouldDismiss(offset, velocity, panel.offsetHeight)) {
        closing = true;
        apply(panel.offsetHeight + 40, true);
        window.setTimeout(() => closeRef.current(), SETTLE_MS);
      } else {
        apply(0, true);
      }
    };

    panel.addEventListener('touchstart', onStart, { passive: true });
    panel.addEventListener('touchmove', onMove, { passive: false });
    panel.addEventListener('touchend', onEnd);
    panel.addEventListener('touchcancel', onEnd);
    return () => {
      panel.removeEventListener('touchstart', onStart);
      panel.removeEventListener('touchmove', onMove);
      panel.removeEventListener('touchend', onEnd);
      panel.removeEventListener('touchcancel', onEnd);
    };
  }, [panelRef, backdropRef, enabled]);
}
