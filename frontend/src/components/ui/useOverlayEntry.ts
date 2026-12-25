import { useEffect, useRef } from 'react';
import { openOverlayEntry } from '../../lib/overlayHistory';

/** While `open`, the back button calls `onClose` instead of leaving the page. */
export function useOverlayEntry(open: boolean, onClose: () => void) {
  const latest = useRef(onClose);
  latest.current = onClose;
  useEffect(() => {
    if (!open) return;
    return openOverlayEntry(() => latest.current());
  }, [open]);
}
