import { useCallback, useEffect, useRef, useState } from 'react';

export const HOVER_DETAIL_DELAY_MS = 350;

function finePointer(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function'
    && window.matchMedia('(hover: hover) and (pointer: fine)').matches;
}

/**
 * Delayed hover/focus intent for a detail panel. Only fine pointers (desktop)
 * open it; touch devices never do. Returns handlers to spread on the anchor.
 */
export function useHoverDetail(delayMs: number = HOVER_DETAIL_DELAY_MS) {
  const [open, setOpen] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const cancel = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
  }, []);
  const show = useCallback(() => {
    if (!finePointer()) return;
    cancel();
    timer.current = setTimeout(() => setOpen(true), delayMs);
  }, [cancel, delayMs]);
  const hide = useCallback(() => {
    cancel();
    setOpen(false);
  }, [cancel]);

  useEffect(() => cancel, [cancel]);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open]);

  return {
    open,
    handlers: {
      onMouseEnter: show,
      onMouseLeave: hide,
      onFocus: show,
      onBlur: hide,
      onMouseDown: hide,
      onContextMenu: hide,
      onDragStart: hide,
    },
  };
}
