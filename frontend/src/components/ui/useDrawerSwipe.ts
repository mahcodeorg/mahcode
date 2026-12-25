import { useEffect, useRef, type RefObject } from 'react';
import { flushSync } from 'react-dom';
import { DRAWER_OPEN_ZONE, drawerCommits, drawerIntent, type DrawerIntent } from '../../lib/drawerSwipe';
import { hasTextSelection, type SwipeGuard } from '../../lib/drawerSwipeGuard';

/** A finger resting this long is a long press (menu, selection, drag and drop). */
const LONG_PRESS_MS = 450;
/** How long after a drag a synthesized click is still swallowed. */
const CLICK_GUARD_MS = 400;

export interface DrawerSwipeOptions {
  /** Element that receives the gesture; the drawer lives inside it. */
  areaRef: RefObject<HTMLElement | null>;
  panelRef: RefObject<HTMLElement | null>;
  backdropRef: RefObject<HTMLElement | null>;
  open: boolean;
  enabled: boolean;
  onOpen: () => void;
  onClose: () => void;
  /** The finger took hold of the drawer, or let go. */
  onDragChange?: (dragging: boolean) => void;
  /** Also leaves long presses, selections and whatever it names alone. */
  guard?: SwipeGuard;
}

/** Text fields, sliders and sideways-scrolled content keep their own drags. */
function ownsHorizontalDrag(target: EventTarget | null, area: HTMLElement): boolean {
  let node = target instanceof Element ? (target as HTMLElement) : null;
  while (node && node !== area) {
    if (node.matches('input:not([type=checkbox]):not([type=radio]), textarea, [contenteditable="true"]')) return true;
    if (node.scrollLeft > 0) return true;
    node = node.parentElement;
  }
  return false;
}

/** Swipe right from the left half to open a drawer, swipe left to close it; it follows the finger. */
export function useDrawerSwipe(options: DrawerSwipeOptions) {
  const latest = useRef(options);
  latest.current = options;
  const { areaRef, enabled } = options;

  useEffect(() => {
    const area = areaRef.current;
    if (!enabled || !area) return;
    let start: { x: number; y: number; opening: boolean } | null = null;
    let intent: DrawerIntent = 'pending';
    let travel = 0;
    let velocity = 0;
    let last = { t: 0, x: 0 };
    let startedAt = 0;
    let dragging = false;
    let clickTimer: number | undefined;

    const swallow = (event: Event) => {
      event.preventDefault();
      event.stopPropagation();
    };
    const allowClicks = () => {
      window.clearTimeout(clickTimer);
      area.removeEventListener('click', swallow, true);
    };
    const setDragging = (next: boolean) => {
      if (dragging === next) return;
      dragging = next;
      latest.current.onDragChange?.(next);
    };

    const width = () => latest.current.panelRef.current?.offsetWidth || 300;

    const paint = (shown: number | null) => {
      const { panelRef, backdropRef } = latest.current;
      const panel = panelRef.current;
      const backdrop = backdropRef.current;
      if (panel) {
        panel.style.transition = shown === null ? '' : 'none';
        panel.style.transform = shown === null ? '' : `translateX(${(shown - 1) * 100}%)`;
      }
      if (backdrop) {
        backdrop.style.transition = shown === null ? '' : 'none';
        backdrop.style.opacity = shown === null ? '' : String(shown);
      }
    };

    const onStart = (event: TouchEvent) => {
      // A second finger (or a lost touchend) puts the drawer back.
      finish(true);
      allowClicks();
      if (event.touches.length !== 1) return;
      const touch = event.touches[0]!;
      const opening = !latest.current.open;
      if (opening) {
        const box = area.getBoundingClientRect();
        if (touch.clientX - box.left > (box.width || window.innerWidth) * DRAWER_OPEN_ZONE) return;
        if (ownsHorizontalDrag(event.target, area)) return;
      }
      if (latest.current.guard?.(event.target, area, opening)) return;
      // Content that is re-rendered mid-swipe no longer bubbles to the area.
      event.target?.addEventListener('touchend', onEnd, { once: true });
      event.target?.addEventListener('touchcancel', onCancel, { once: true });
      startedAt = event.timeStamp;
      start = { x: touch.clientX, y: touch.clientY, opening };
      intent = 'pending';
      travel = 0;
      velocity = 0;
      last = { t: event.timeStamp, x: touch.clientX };
    };

    const onMove = (event: TouchEvent) => {
      if (!start || event.touches.length !== 1) return;
      const touch = event.touches[0]!;
      const direction = start.opening ? 1 : -1;
      const dx = touch.clientX - start.x;
      const dy = touch.clientY - start.y;
      if (intent === 'pending') {
        const guarded = latest.current.guard !== undefined;
        if (guarded && (event.timeStamp - startedAt > LONG_PRESS_MS || (start.opening && hasTextSelection()))) {
          start = null;
          return;
        }
        // Claim a sideways drag from its first move: once native scrolling
        // starts, preventDefault is ignored.
        if (dx * direction > 0 && Math.abs(dx) > Math.abs(dy) && event.cancelable) event.preventDefault();
        intent = drawerIntent(dx, dy, direction);
        if (intent === 'drag') {
          (document.activeElement as HTMLElement | null)?.blur?.();
          setDragging(true);
        }
      }
      if (intent !== 'drag') return;
      if (event.cancelable) event.preventDefault();
      const dt = event.timeStamp - last.t;
      if (dt > 0) velocity = ((touch.clientX - last.x) * direction) / dt;
      last = { t: event.timeStamp, x: touch.clientX };
      travel = Math.min(width(), Math.max(0, dx * direction));
      const fraction = travel / width();
      paint(start.opening ? fraction : 1 - fraction);
    };

    const finish = (cancelled: boolean) => {
      if (!start) return;
      const { opening } = start;
      start = null;
      if (intent !== 'drag') return;
      intent = 'pending';
      if (!cancelled && latest.current.guard) {
        area.addEventListener('click', swallow, true);
        clickTimer = window.setTimeout(allowClicks, CLICK_GUARD_MS);
      }
      // Apply the new state first so the panel animates on from the finger.
      if (!cancelled && drawerCommits(travel, velocity, width())) {
        flushSync(() => (opening ? latest.current.onOpen() : latest.current.onClose()));
      }
      paint(null);
      setDragging(false);
    };
    /** A context menu or a native drag took the finger over. */
    const onTakenOver = () => {
      if (latest.current.guard) finish(true);
    };
    const onEnd = () => finish(false);
    const onCancel = () => finish(true);

    area.addEventListener('touchstart', onStart, { passive: true });
    area.addEventListener('touchmove', onMove, { passive: false });
    area.addEventListener('touchend', onEnd);
    area.addEventListener('touchcancel', onCancel);
    area.addEventListener('contextmenu', onTakenOver);
    area.addEventListener('dragstart', onTakenOver);
    return () => {
      area.removeEventListener('touchstart', onStart);
      area.removeEventListener('touchmove', onMove);
      area.removeEventListener('touchend', onEnd);
      area.removeEventListener('touchcancel', onCancel);
      area.removeEventListener('contextmenu', onTakenOver);
      area.removeEventListener('dragstart', onTakenOver);
      allowClicks();
      paint(null);
      setDragging(false);
    };
  }, [areaRef, enabled]);
}
