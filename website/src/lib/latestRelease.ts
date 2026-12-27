import { useEffect, useState } from 'react';
import { readRelease, type ReleaseDownloads } from '../content/releaseDownloads';

let known: ReleaseDownloads | null = null;
let pending: Promise<ReleaseDownloads | null> | undefined;

/** Asks once per page load. Never fails: null means we can't tell. */
export function loadRelease(): Promise<ReleaseDownloads | null> {
  pending ??= fetch('/api/latest-release', { signal: AbortSignal.timeout?.(10_000) })
    .then((response) => (response.ok ? response.json() : null))
    .then((answer) => (known = readRelease(answer)))
    .catch(() => null);
  return pending;
}

/** null while loading and when we can't tell. */
export function useRelease(): ReleaseDownloads | null {
  const [release, setRelease] = useState(known);
  useEffect(() => {
    let mounted = true;
    void loadRelease().then((answer) => mounted && setRelease(answer));
    return () => {
      mounted = false;
    };
  }, []);
  return release;
}
