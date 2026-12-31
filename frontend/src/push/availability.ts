// Whether this app can do push at all. The phone apps know at once; the Mac
// app's shell has to be asked, as an older one has no push.

import { useSyncExternalStore } from 'react';
import { isCapacitorNative, macBridge } from '../lib/platform';
import { detectMacPush } from './macNative';
import { pushNative, setMacPush } from './native';

const listeners = new Set<() => void>();
let asked = false;

function ask(): void {
  const bridge = isCapacitorNative() ? null : macBridge();
  if (asked || !bridge) return;
  asked = true;
  void detectMacPush(bridge).then((found) => {
    if (!found) return;
    setMacPush(found);
    for (const listener of listeners) listener();
  });
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  ask();
  return () => listeners.delete(listener);
}

const available = () => pushNative() !== null;

export function usePushAvailable(): boolean {
  return useSyncExternalStore(subscribe, available, available);
}

/** Tests: forget what an earlier bridge answered. */
export function resetPushAvailability(): void {
  asked = false;
}
