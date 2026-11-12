// React view of `store/authState`, with a live clock while a throttle counts
// down (and a re-render when it expires).

import { useEffect, useState, useSyncExternalStore } from 'react';
import { anyThrottled, getAuthState, getAuthVersion, subscribeAuthState, type AuthState } from '../store/authState';

export interface AuthView {
  state: AuthState;
  /** Clock used for countdown text; ticks every second while throttled. */
  now: number;
}

/**
 * A clock that re-renders on every auth state change and once a second while
 * any server is throttled.
 */
export function useAuthClock(): number {
  const version = useSyncExternalStore(subscribeAuthState, getAuthVersion);
  const [now, setNow] = useState(() => Date.now());
  const ticking = anyThrottled(now);

  // Re-read the clock whenever the store changes so a fresh throttle is seen.
  useEffect(() => setNow(Date.now()), [version]);

  useEffect(() => {
    if (!ticking) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [ticking]);

  return now;
}

/** Auth state of one server (keyed like `authKey`, normally the server id). */
export function useAuthState(key: string): AuthView {
  const now = useAuthClock();
  return { state: getAuthState(key, now), now };
}
