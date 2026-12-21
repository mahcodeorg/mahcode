import { clsx } from 'clsx';
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { SheetGrabber } from './SheetGrabber';
import { useSwipeDismiss } from './useSwipeDismiss';
import { computeMobileSheetBounds, placeAnchored, type AnchorPlacement, type MobileSheetBounds } from '../../lib/anchor';

const DESKTOP_QUERY = '(min-width: 640px)';

function useIsDesktop(): boolean {
  const [desktop, setDesktop] = useState(() => typeof window !== 'undefined' && window.matchMedia(DESKTOP_QUERY).matches);
  useEffect(() => {
    const media = window.matchMedia(DESKTOP_QUERY);
    const onChange = () => setDesktop(media.matches);
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, []);
  return desktop;
}

/**
 * Floating surface rendered into `document.body` so no ancestor stacking
 * context (backdrop-filter, transforms) or overflow can clip or cover it.
 * Desktop: fixed-position card anchored to `anchorRef`, flipped/clamped to the
 * viewport. Phones: bottom sheet over a dimmed backdrop.
 */
export function Popover({
  anchorRef,
  onClose,
  side,
  align,
  width = 320,
  maxHeight = 420,
  label,
  sheetOnMobile = true,
  matchAnchorWidth = false,
  tone = 'default',
  children,
}: {
  anchorRef: RefObject<HTMLElement>;
  onClose: () => void;
  side: 'up' | 'down';
  align: 'start' | 'end';
  width?: number;
  maxHeight?: number;
  label: string;
  /** Phones get a bottom sheet by default; false keeps the anchored card (e.g. composer suggestions). */
  sheetOnMobile?: boolean;
  /** Size the card to the anchor's width instead of `width`. */
  matchAnchorWidth?: boolean;
  /** `shell` puts the card on the darker sidebar surface with the sidebar's hairline border. */
  tone?: 'default' | 'shell';
  children: ReactNode;
}) {
  const desktop = useIsDesktop() || !sheetOnMobile;
  const panelRef = useRef<HTMLDivElement>(null);
  const backdropRef = useRef<HTMLDivElement>(null);
  const [placement, setPlacement] = useState<AnchorPlacement | null>(null);
  const [mobileBox, setMobileBox] = useState<MobileSheetBounds | null>(null);

  const reposition = useCallback(() => {
    const anchor = anchorRef.current;
    if (!anchor) return;
    const rect = anchor.getBoundingClientRect();
    const w = matchAnchorWidth ? rect.width : width;
    const next = placeAnchored(rect, { width: window.innerWidth, height: window.innerHeight }, { side, align, width: w, maxHeight });
    setPlacement((prev) =>
      prev &&
      prev.side === next.side &&
      prev.left === next.left &&
      prev.width === next.width &&
      prev.top === next.top &&
      prev.bottom === next.bottom &&
      prev.maxHeight === next.maxHeight
        ? prev
        : next,
    );
  }, [anchorRef, side, align, width, maxHeight, matchAnchorWidth]);

  useLayoutEffect(() => {
    if (!desktop) return;
    reposition();
    const onScroll = (event: Event) => {
      // Scrolling inside the popover list cannot move its anchor; skip re-layout.
      if (panelRef.current?.contains(event.target as Node)) return;
      reposition();
    };
    window.addEventListener('resize', reposition);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('resize', reposition);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [desktop, reposition]);

  useLayoutEffect(() => {
    if (desktop) {
      setMobileBox(null);
      return;
    }
    const update = () => {
      const next = computeMobileSheetBounds(window.innerHeight, window.visualViewport);
      setMobileBox((prev) => (prev && prev.bottom === next.bottom && prev.maxHeight === next.maxHeight ? prev : next));
    };
    update();
    const vv = window.visualViewport;
    vv?.addEventListener('resize', update);
    vv?.addEventListener('scroll', update);
    window.addEventListener('resize', update);
    return () => {
      vv?.removeEventListener('resize', update);
      vv?.removeEventListener('scroll', update);
      window.removeEventListener('resize', update);
    };
  }, [desktop]);

  useEffect(() => {
    const onDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (panelRef.current?.contains(target) || anchorRef.current?.contains(target)) return;
      // Portalled satellites (e.g. the model picker's "More models" flyout) count as inside.
      if (target instanceof Element && target.closest('[data-popover-inside]')) return;
      onClose();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      onClose();
      anchorRef.current?.focus();
    };
    document.addEventListener('pointerdown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('pointerdown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [anchorRef, onClose]);

  useSwipeDismiss(panelRef, onClose, { enabled: !desktop, backdropRef });

  const surface =
    tone === 'shell'
      ? 'flex flex-col border border-border/60 bg-shell text-fg shadow-xl shadow-black/10 dark:shadow-black/50'
      : 'flex flex-col border border-border bg-surface text-fg shadow-2xl shadow-black/40';

  if (!desktop) {
    return createPortal(
      <div className="fixed inset-0 z-popover" role="presentation">
        <div ref={backdropRef} className="absolute inset-0 bg-black/40" aria-hidden />
        <div
          ref={panelRef}
          role="dialog"
          aria-label={label}
          className={clsx(
            surface,
            (!mobileBox || mobileBox.bottom === 0) && 'pb-safe',
            'absolute inset-x-0 bottom-0 max-h-[85dvh] rounded-t-2xl overflow-hidden',
          )}
          style={mobileBox ? { bottom: mobileBox.bottom, maxHeight: mobileBox.maxHeight } : undefined}
        >
          <SheetGrabber />
          {children}
        </div>
      </div>,
      document.body,
    );
  }

  return createPortal(
    <div
      ref={panelRef}
      role="dialog"
      aria-label={label}
      className={`${surface} fixed z-popover rounded-xl`}
      style={
        placement
          ? { left: placement.left, top: placement.top, bottom: placement.bottom, width: placement.width, maxHeight: placement.maxHeight }
          : { visibility: 'hidden', left: 0, top: 0, width }
      }
    >
      {children}
    </div>,
    document.body,
  );
}
