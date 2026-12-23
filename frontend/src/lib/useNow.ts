// The shared clock behind "5m ago" texts. Rows take it as a value, so the React
// compiler's memoization cannot leave them frozen at their first render.

import { useSyncExternalStore } from 'react';

export const CLOCK_TICK_MS = 30_000;

let now = Date.now();
let timer: ReturnType<typeof setInterval> | null = null;
const listeners = new Set<() => void>();

function tick() {
  now = Date.now();
  for (const listener of listeners) listener();
}

/** Runs one timer while anyone listens and the tab is visible. */
function run() {
  const wanted = listeners.size > 0 && !document.hidden;
  if (wanted && timer === null) timer = setInterval(tick, CLOCK_TICK_MS);
  if (!wanted && timer !== null) {
    clearInterval(timer);
    timer = null;
  }
}

function onVisibility() {
  if (!document.hidden) tick();
  run();
}

function subscribe(listener: () => void) {
  if (listeners.size === 0) {
    now = Date.now();
    document.addEventListener('visibilitychange', onVisibility);
  }
  listeners.add(listener);
  run();
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) document.removeEventListener('visibilitychange', onVisibility);
    run();
  };
}

const snapshot = () => now;

/** The current time, refreshed every 30 s and as soon as the tab is shown again. */
export function useNow(): number {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
