// Drag handle on the desktop sidebar's right edge. Width is clamped and
// persisted per device; double-click (or Home on the focused handle) resets
// to the default and forgets the saved width.

import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

export const SIDEBAR_MIN = 220;
export const SIDEBAR_MAX = 560;
export const SIDEBAR_DEFAULT = 420;
export const SIDEBAR_WIDTH_KEY = 'mahcode.sidebar.width';
const KEY_STEP = 16;

type KeyValue = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

/** Clamp to [min, max] and to what the viewport can spare (keeps ≥ 480px for the session column). */
export function clampSidebarWidth(width: number, viewport = Number.POSITIVE_INFINITY): number {
  const viewportMax = Math.max(SIDEBAR_MIN, viewport - 480);
  const max = Math.min(SIDEBAR_MAX, viewportMax);
  if (!Number.isFinite(width)) return Math.min(SIDEBAR_DEFAULT, max);
  return Math.round(Math.min(max, Math.max(SIDEBAR_MIN, width)));
}

/** The saved preference, or null when the user has none (the default applies). */
export function readSidebarWidth(store: KeyValue | null): number | null {
  const raw = store?.getItem(SIDEBAR_WIDTH_KEY);
  const parsed = raw ? Number(raw) : NaN;
  return Number.isFinite(parsed) ? clampSidebarWidth(parsed) : null;
}

export function writeSidebarWidth(store: KeyValue | null, width: number): void {
  try {
    store?.setItem(SIDEBAR_WIDTH_KEY, String(Math.round(width)));
  } catch {
    // Storage full or blocked: the width simply does not persist.
  }
}

export function clearSidebarWidth(store: KeyValue | null): void {
  try {
    store?.removeItem(SIDEBAR_WIDTH_KEY);
  } catch {
    // Storage blocked: nothing was saved either.
  }
}

function storage(): Storage | null {
  try {
    return typeof window === 'undefined' ? null : window.localStorage;
  } catch {
    return null;
  }
}

const viewportWidth = () => (typeof window === 'undefined' ? Number.POSITIVE_INFINITY : window.innerWidth);

/**
 * Sidebar width state. The preferred width is kept apart from the displayed one,
 * which also depends on the viewport: a window that shrinks and grows again gets
 * the preference back, and only a user resize ever overwrites it.
 */
export function useSidebarWidth() {
  const [preferred, setPreferred] = useState(() => readSidebarWidth(storage()));
  const [dragWidth, setDragWidth] = useState<number | null>(null);
  const [viewport, setViewport] = useState(viewportWidth);
  const width = dragWidth ?? clampSidebarWidth(preferred ?? SIDEBAR_DEFAULT, viewport);

  /** `null` resets to the default; `persist: false` previews a drag in progress. */
  const setWidth = useCallback(
    (next: number | null, persist = true) => {
      if (next === null) {
        setDragWidth(null);
        setPreferred(null);
        clearSidebarWidth(storage());
        return;
      }
      const clamped = clampSidebarWidth(next, viewportWidth());
      if (!persist) {
        setDragWidth(clamped);
        return;
      }
      setDragWidth(null);
      // A click on the handle, or a push against the limit, changes nothing and
      // must not replace a wider preference with the viewport-limited width.
      if (clamped === clampSidebarWidth(preferred ?? SIDEBAR_DEFAULT, viewportWidth())) return;
      setPreferred(clamped);
      writeSidebarWidth(storage(), clamped);
    },
    [preferred],
  );

  useEffect(() => {
    const onResize = () => setViewport(viewportWidth());
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  return { width, setWidth };
}

export function SidebarResizer({ width, onResize }: { width: number; onResize: (width: number | null, persist?: boolean) => void }) {
  const drag = useRef<{ startX: number; startWidth: number; last: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { startX: e.clientX, startWidth: width, last: width };
    setDragging(true);
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    d.last = d.startWidth + (e.clientX - d.startX);
    onResize(d.last, false);
  };
  const end = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    setDragging(false);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    onResize(d.last, true);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'ArrowLeft') onResize(width - KEY_STEP);
    else if (e.key === 'ArrowRight') onResize(width + KEY_STEP);
    else if (e.key === 'Home') onResize(null);
    else return;
    e.preventDefault();
  };

  // While dragging, keep the resize cursor everywhere and stop text selection.
  useEffect(() => {
    if (!dragging) return;
    const { cursor, userSelect } = document.body.style;
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';
    return () => {
      document.body.style.cursor = cursor;
      document.body.style.userSelect = userSelect;
    };
  }, [dragging]);

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      aria-valuemin={SIDEBAR_MIN}
      aria-valuemax={SIDEBAR_MAX}
      aria-valuenow={width}
      tabIndex={0}
      title="Drag to resize · double-click to reset"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={end}
      onPointerCancel={end}
      onDoubleClick={() => onResize(null)}
      onKeyDown={onKeyDown}
      className="group absolute inset-y-0 -right-1 z-10 w-2 cursor-col-resize touch-none focus-visible:outline-none"
    >
      <div
        className={
          'mx-auto h-full w-px transition-colors ' +
          (dragging ? 'bg-accent' : 'bg-transparent group-hover:bg-accent/60 group-focus-visible:bg-accent')
        }
      />
    </div>
  );
}
