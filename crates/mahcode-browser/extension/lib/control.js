// Stop state shared by the service worker and the tools: which sessions the
// user stopped, and which tabs are receiving agent input right now.

import { inputActive, stoppedRecently } from "./stop.js";

const stoppedAt = new Map(); // session -> ms
const waiters = new Map(); // session -> Set<() => void>
const busy = new Map(); // tabId -> busy-until ms (Infinity while dispatching)
const running = new Map(); // tabId -> input actions in flight

/** Record a Stop and wake every request of the session still in flight. */
export function markStopped(session) {
  stoppedAt.set(session, Date.now());
  for (const wake of waiters.get(session) || []) wake();
  waiters.delete(session);
}

export function isStopped(session) {
  return stoppedRecently(stoppedAt.get(session), Date.now());
}

/** Resolves when `session` is stopped; `cancel()` forgets the waiter. */
export function whenStopped(session) {
  let wake;
  const promise = new Promise((resolve) => (wake = resolve));
  if (!waiters.has(session)) waiters.set(session, new Set());
  waiters.get(session).add(wake);
  return { promise, cancel: () => waiters.get(session) && waiters.get(session).delete(wake) };
}

/** Run agent input on a tab, marking it so the page's Stop cannot be pressed by it. */
export async function withInput(tabId, fn) {
  running.set(tabId, (running.get(tabId) || 0) + 1);
  busy.set(tabId, Infinity);
  try {
    return await fn();
  } finally {
    const left = running.get(tabId) - 1;
    if (left > 0) running.set(tabId, left);
    else {
      running.delete(tabId);
      busy.set(tabId, Date.now());
    }
  }
}

export function agentInputActive(tabId) {
  return inputActive(busy.get(tabId), Date.now());
}
