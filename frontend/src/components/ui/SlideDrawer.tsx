import { clsx } from 'clsx';
import { startTransition, useEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';
import type { SwipeGuard } from '../../lib/drawerSwipeGuard';
import { useDrawerSwipe } from './useDrawerSwipe';

export interface SlideDrawerProps {
  open: boolean;
  onClose: () => void;
  /** With `swipeArea`, enables swiping the drawer open and closed. */
  onOpen?: () => void;
  swipeArea?: RefObject<HTMLElement | null>;
  /** Positioning of the whole layer, e.g. `fixed inset-0`. */
  className: string;
  /** Width and surface of the sliding panel. */
  panelClassName: string;
  panelStyle?: CSSProperties;
  panelId?: string;
  panelRef?: RefObject<HTMLElement | null>;
  swipeGuard?: SwipeGuard;
  /** Render the children only while the panel can be seen. */
  unmountWhenClosed?: boolean;
  children: ReactNode;
}

const NO_AREA: RefObject<HTMLElement | null> = { current: null };
/** Outlasts the panel's slide, so it does not leave the screen empty. */
const SLIDE_OUT_MS = 250;

/** True while `visible`, and for one slide-out afterwards. */
function useLingering(visible: boolean): boolean {
  const [present, setPresent] = useState(visible);
  if (visible && !present) setPresent(true);
  useEffect(() => {
    if (visible || !present) return;
    const timer = window.setTimeout(() => setPresent(false), SLIDE_OUT_MS);
    return () => window.clearTimeout(timer);
  }, [visible, present]);
  return visible || present;
}

/** Left slide-over with a dimmed backdrop: the phone sidebar and the phone settings menu. */
export function SlideDrawer(p: SlideDrawerProps) {
  const ownPanelRef = useRef<HTMLElement>(null);
  const panelRef = p.panelRef ?? ownPanelRef;
  const backdropRef = useRef<HTMLButtonElement>(null);
  const [dragging, setDragging] = useState(false);
  const present = useLingering(p.open || dragging);
  useDrawerSwipe({
    areaRef: p.swipeArea ?? NO_AREA,
    panelRef,
    backdropRef,
    open: p.open,
    enabled: p.swipeArea !== undefined && p.onOpen !== undefined,
    onOpen: () => p.onOpen?.(),
    onClose: p.onClose,
    // A transition, so building the content does not stall the finger.
    onDragChange: p.unmountWhenClosed ? (next) => startTransition(() => setDragging(next)) : undefined,
    guard: p.swipeGuard,
  });

  return (
    <div className={clsx(p.className, p.open ? 'pointer-events-auto' : 'pointer-events-none')} aria-hidden={!p.open}>
      <button
        ref={backdropRef}
        type="button"
        aria-label="Close menu"
        tabIndex={p.open ? 0 : -1}
        className={clsx(
          'absolute inset-0 bg-black/40 transition-opacity motion-reduce:transition-none',
          p.open ? 'opacity-100' : 'opacity-0',
        )}
        onClick={p.onClose}
      />
      <aside
        ref={panelRef}
        id={p.panelId}
        inert={!p.open}
        className={clsx(
          'absolute inset-y-0 left-0 flex transition-transform duration-200 motion-reduce:transition-none',
          p.panelClassName,
          p.open ? 'translate-x-0' : '-translate-x-full',
        )}
        style={p.panelStyle}
      >
        {!p.unmountWhenClosed || present ? p.children : null}
      </aside>
    </div>
  );
}
