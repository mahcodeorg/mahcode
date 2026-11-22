import { clsx } from 'clsx';
import { RotateCcw, X, ZoomIn, ZoomOut } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { createPortal } from 'react-dom';
import { IDENTITY, MIN_SCALE, panBy, toggleZoom, wheelFactor, zoomAt, type Size, type View } from '../../lib/zoom';

type Point = { x: number; y: number };

const TAP_SLOP = 8;
const DOUBLE_TAP_MS = 300;
const STEP = 1.5;

const BUTTON =
  'flex h-9 w-9 items-center justify-center rounded-full bg-black/60 text-white/90 hover:bg-black/80 hover:text-white focus-visible:outline focus-visible:outline-2 focus-visible:outline-white';

/**
 * Full-screen image viewer with pinch / wheel / trackpad zoom, drag to pan
 * and double-tap to zoom. A tap outside the image (unzoomed) or Escape closes.
 */
export function ZoomLightbox({ url, alt = '', onClose }: { url: string; alt?: string; onClose: () => void }) {
  const stageRef = useRef<HTMLDivElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const [view, setViewState] = useState<View>(IDENTITY);
  const viewRef = useRef<View>(IDENTITY);
  const [smooth, setSmooth] = useState(true);
  const pointers = useRef(new Map<number, Point>());
  const gesture = useRef<{ start: Point; startTime: number; moved: boolean; onImage: boolean } | null>(null);
  const lastTap = useRef<{ at: number; point: Point } | null>(null);

  const setView = useCallback((next: View, animate: boolean) => {
    viewRef.current = next;
    setSmooth(animate);
    setViewState(next);
  }, []);

  /** Layout size of the image (transforms do not affect offset sizes). */
  const size = useCallback((): Size => {
    const img = imgRef.current;
    return { width: img?.offsetWidth ?? 0, height: img?.offsetHeight ?? 0 };
  }, []);

  /** Screen point as an offset from the image's layout centre. */
  const local = useCallback((clientX: number, clientY: number): Point => {
    const rect = stageRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    return { x: clientX - (rect.left + rect.width / 2), y: clientY - (rect.top + rect.height / 2) };
  }, []);

  const zoomBy = useCallback(
    (factor: number) => setView(zoomAt(viewRef.current, { x: 0, y: 0 }, viewRef.current.scale * factor, size()), true),
    [setView, size],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
      else if (event.key === '+' || event.key === '=') zoomBy(STEP);
      else if (event.key === '-') zoomBy(1 / STEP);
      else if (event.key === '0') setView(IDENTITY, true);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, setView, zoomBy]);

  // Wheel / trackpad pinch: a non-passive listener so the page never zooms.
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const point = local(event.clientX, event.clientY);
      const current = viewRef.current;
      if (!event.ctrlKey && current.scale > MIN_SCALE && Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
        setView(panBy(current, -event.deltaX, -event.deltaY, size()), false);
        return;
      }
      setView(zoomAt(current, point, current.scale * wheelFactor(event.deltaY, event.ctrlKey), size()), false);
    };
    stage.addEventListener('wheel', onWheel, { passive: false });
    return () => stage.removeEventListener('wheel', onWheel);
  }, [local, setView, size]);

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if ((event.target as HTMLElement).closest('[data-lightbox-controls]')) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    pointers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (pointers.current.size === 1) {
      gesture.current = {
        start: { x: event.clientX, y: event.clientY },
        startTime: event.timeStamp,
        moved: false,
        onImage: event.target === imgRef.current,
      };
    } else if (gesture.current) {
      gesture.current.moved = true; // a pinch is never a tap
    }
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const previous = pointers.current.get(event.pointerId);
    if (!previous) return;
    const next = { x: event.clientX, y: event.clientY };
    const g = gesture.current;
    if (g && Math.hypot(next.x - g.start.x, next.y - g.start.y) > TAP_SLOP) g.moved = true;

    if (pointers.current.size >= 2) {
      const other = [...pointers.current.entries()].find(([id]) => id !== event.pointerId)?.[1];
      if (!other) return;
      const before = {
        dist: Math.hypot(previous.x - other.x, previous.y - other.y),
        mid: { x: (previous.x + other.x) / 2, y: (previous.y + other.y) / 2 },
      };
      const after = {
        dist: Math.hypot(next.x - other.x, next.y - other.y),
        mid: { x: (next.x + other.x) / 2, y: (next.y + other.y) / 2 },
      };
      pointers.current.set(event.pointerId, next);
      if (before.dist < 1) return;
      const current = viewRef.current;
      const mid = local(after.mid.x, after.mid.y);
      const zoomed = zoomAt(current, mid, current.scale * (after.dist / before.dist), size());
      setView(panBy(zoomed, after.mid.x - before.mid.x, after.mid.y - before.mid.y, size()), false);
      return;
    }
    pointers.current.set(event.pointerId, next);
    if (viewRef.current.scale > MIN_SCALE) {
      setView(panBy(viewRef.current, next.x - previous.x, next.y - previous.y, size()), false);
    }
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!pointers.current.delete(event.pointerId)) return;
    if (pointers.current.size > 0) return;
    const g = gesture.current;
    gesture.current = null;
    if (!g || g.moved || event.type === 'pointercancel') return;
    const point = local(event.clientX, event.clientY);
    const tap = lastTap.current;
    if (tap && event.timeStamp - tap.at < DOUBLE_TAP_MS && Math.hypot(point.x - tap.point.x, point.y - tap.point.y) < 30) {
      lastTap.current = null;
      setView(toggleZoom(viewRef.current, point, size()), true);
      return;
    }
    lastTap.current = { at: event.timeStamp, point };
    if (!g.onImage && viewRef.current.scale <= MIN_SCALE) onClose();
  };

  const zoomed = view.scale > MIN_SCALE;
  return createPortal(
    <div className="fixed inset-0 z-modal bg-black/80" role="dialog" aria-modal="true" aria-label="Image">
      <div
        ref={stageRef}
        className={clsx('absolute inset-0 flex select-none items-center justify-center overflow-hidden p-4', zoomed ? 'cursor-grab' : 'cursor-zoom-out')}
        style={{ touchAction: 'none' }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
      >
        <img
          ref={imgRef}
          src={url}
          alt={alt}
          draggable={false}
          className={clsx('max-h-full max-w-full rounded-lg object-contain shadow-xl', !zoomed && 'cursor-zoom-in')}
          style={{
            transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})`,
            transition: smooth ? 'transform 160ms ease-out' : 'none',
            willChange: 'transform',
          }}
        />
      </div>
      <div
        data-lightbox-controls
        className="absolute right-3 flex items-center gap-2"
        style={{ top: 'max(0.75rem, env(safe-area-inset-top))' }}
      >
        <button type="button" className={BUTTON} aria-label="Zoom out" title="Zoom out (-)" onClick={() => zoomBy(1 / STEP)} disabled={!zoomed}>
          <ZoomOut className="h-4 w-4" />
        </button>
        <span className="min-w-[3.25rem] rounded-full bg-black/60 px-2 py-1 text-center text-xs tabular-nums text-white/90" aria-live="polite">
          {Math.round(view.scale * 100)}%
        </span>
        <button type="button" className={BUTTON} aria-label="Zoom in" title="Zoom in (+)" onClick={() => zoomBy(STEP)}>
          <ZoomIn className="h-4 w-4" />
        </button>
        <button type="button" className={BUTTON} aria-label="Reset zoom" title="Reset (0)" onClick={() => setView(IDENTITY, true)} disabled={!zoomed}>
          <RotateCcw className="h-4 w-4" />
        </button>
        <button type="button" className={BUTTON} aria-label="Close image" title="Close (Esc)" onClick={onClose}>
          <X className="h-4 w-4" />
        </button>
      </div>
    </div>,
    document.body,
  );
}
