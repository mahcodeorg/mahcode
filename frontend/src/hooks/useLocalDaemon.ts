import { useEffect, useRef, useState } from 'react';
import { RETRY_SECONDS, probeCandidates, probeLocal, type Probe } from '../lib/localDaemon';

/**
 * Looks for the local mahcode while `active`, at once and then ever less often.
 * Nothing runs while the page is hidden; showing it checks again at once.
 * Returns null until the first answer.
 */
export function useLocalDaemon(active: boolean, onFound: (found: Probe & { kind: 'ok' }) => void): Probe | null {
  const [probe, setProbe] = useState<Probe | null>(null);
  const found = useRef(onFound);
  found.current = onFound;

  useEffect(() => {
    if (!active) return;
    let stopped = false;
    let running = false;
    let attempt = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const check = async () => {
      if (stopped || running) return;
      clearTimeout(timer);
      running = true;
      const result = await probeLocal(probeCandidates(window.location));
      running = false;
      if (stopped) return;
      if (result.kind === 'ok') {
        stopped = true;
        found.current(result);
        return;
      }
      setProbe(result);
      if (document.hidden) return;
      const seconds = RETRY_SECONDS[Math.min(attempt++, RETRY_SECONDS.length - 1)]!;
      timer = setTimeout(() => void check(), seconds * 1000);
    };
    const onVisibility = () => {
      if (document.hidden) {
        clearTimeout(timer);
        return;
      }
      attempt = 0;
      void check();
    };
    document.addEventListener('visibilitychange', onVisibility);
    void check();
    return () => {
      stopped = true;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [active]);

  return probe;
}
