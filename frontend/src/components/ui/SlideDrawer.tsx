import { clsx } from 'clsx';
import { useRef, type CSSProperties, type ReactNode, type RefObject } from 'react';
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
  children: ReactNode;
}

const NO_AREA: RefObject<HTMLElement | null> = { current: null };

/** Left slide-over with a dimmed backdrop: the phone sidebar and the phone settings menu. */
export function SlideDrawer(p: SlideDrawerProps) {
  const ownPanelRef = useRef<HTMLElement>(null);
  const panelRef = p.panelRef ?? ownPanelRef;
  const backdropRef = useRef<HTMLButtonElement>(null);
  useDrawerSwipe({
    areaRef: p.swipeArea ?? NO_AREA,
    panelRef,
    backdropRef,
    open: p.open,
    enabled: p.swipeArea !== undefined && p.onOpen !== undefined,
    onOpen: () => p.onOpen?.(),
    onClose: p.onClose,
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
        {p.children}
      </aside>
    </div>
  );
}
