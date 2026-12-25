import { useEffect, useRef } from 'react';
import { openOverlayEntry } from '../../lib/overlayHistory';

/** While `open`, the back button calls `onClose` instead of leaving the page. */
export function useOverlayEntry(
  open: boolean,
  onClose: () => boolean | void,
  { navigation = false } = {},
) {
  const latest = useRef(onClose);
  latest.current = onClose;
  useEffect(() => {
    if (!open) return;
    return openOverlayEntry(() => latest.current(), { navigation });
  }, [open, navigation]);
}
