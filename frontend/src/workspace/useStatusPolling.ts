// Light polling for status-bar data: once on mount, every `intervalMs`, and
// when the window regains focus. Failures leave the last value (or null).

import { useEffect, useState } from 'react';

export const STATUS_POLL_MS = 5 * 60_000;

export function usePolled<T>(load: () => Promise<T>, deps: readonly unknown[], intervalMs = STATUS_POLL_MS): T | null {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let cancelled = false;
    setValue(null);
    const run = () => {
      load()
        .then((next) => !cancelled && setValue(next))
        .catch(() => !cancelled && setValue(null));
    };
    const onVisible = () => {
      if (document.visibilityState === 'visible') run();
    };
    run();
    const timer = setInterval(run, intervalMs);
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('focus', run);
    return () => {
      cancelled = true;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('focus', run);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  return value;
}
