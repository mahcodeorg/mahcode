import { useCallback, useEffect, useRef } from 'react';

const MARK = 'mahcodeOverlay';
/** Longest wait for the history traversal before carrying on without it. */
const TRAVERSE_TIMEOUT_MS = 400;

/**
 * Lets the back button (Android, or the browser's) close an overlay: opening it
 * adds a history entry that back removes. Android's WebView goes back in history
 * by itself, so no native listener is needed.
 *
 * `arm` when the overlay opens; `release` when it closes any other way. `then`
 * runs once the entry is gone, so it may safely rewrite the URL.
 */
export function useBackDismiss(onBack: () => void) {
  const armed = useRef(false);
  const pending = useRef<(() => void) | null>(null);
  const onBackRef = useRef(onBack);
  onBackRef.current = onBack;

  const settle = useCallback(() => {
    const run = pending.current;
    pending.current = null;
    run?.();
  }, []);

  useEffect(() => {
    const onPop = () => {
      if (pending.current) {
        // After the events this traversal queued (`hashchange`).
        window.setTimeout(settle, 0);
      } else if (armed.current && !window.history.state?.[MARK]) {
        armed.current = false;
        onBackRef.current();
      }
    };
    window.addEventListener('popstate', onPop);
    return () => {
      window.removeEventListener('popstate', onPop);
      if (armed.current && window.history.state?.[MARK]) window.history.replaceState(null, '');
      armed.current = false;
    };
  }, [settle]);

  const arm = useCallback(() => {
    if (armed.current) return;
    try {
      window.history.pushState({ ...window.history.state, [MARK]: true }, '');
      armed.current = true;
    } catch {
      /* sandboxed contexts may block history access */
    }
  }, []);

  const release = useCallback(
    (then?: () => void) => {
      if (!armed.current) {
        then?.();
        return;
      }
      armed.current = false;
      pending.current = then ?? (() => undefined);
      window.history.back();
      window.setTimeout(settle, TRAVERSE_TIMEOUT_MS);
    },
    [settle],
  );

  return { arm, release };
}
