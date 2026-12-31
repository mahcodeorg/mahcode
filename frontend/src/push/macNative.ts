// The Mac side of notifications: `PushNative` over the `mahcodeMac` bridge
// (`macos/Sources/PushService.swift`). Only an app shell that knows
// `push.info` gets one; an older shell answers "unknown bridge op".

import type { MacBridge } from '../lib/platform';
import type { PushNative, PushPermission, PushSupportInfo } from './native';

export const MAC_PUSH_TOKEN_EVENT = 'mahcode:push-token';
export const MAC_PUSH_ERROR_EVENT = 'mahcode:push-error';
export const MAC_PUSH_TAP_EVENT = 'mahcode:push-tap';

type Target = Pick<Window, 'addEventListener' | 'removeEventListener'>;

/** Holds what arrives before anyone listens, then hands it over. */
function channel<T>() {
  let listener: ((value: T) => void) | null = null;
  const waiting: T[] = [];
  return {
    send(value: T) {
      if (listener) listener(value);
      else waiting.push(value);
    },
    listen(next: (value: T) => void) {
      listener = next;
      waiting.splice(0).forEach((value) => next(value));
    },
  };
}

function macPush(bridge: MacBridge, target: Target): PushNative {
  const tokens = channel<string>();
  const errors = channel<string>();
  const taps = channel<unknown>();
  const text = (into: ReturnType<typeof channel<string>>, value: unknown) => {
    if (typeof value === 'string' && value) into.send(value);
  };
  const detail = (event: Event) => (event as CustomEvent<unknown>).detail;
  // Listen first, then drain: the app sends events only after a drain.
  target.addEventListener(MAC_PUSH_TOKEN_EVENT, (event) => text(tokens, detail(event)));
  target.addEventListener(MAC_PUSH_ERROR_EVENT, (event) => text(errors, detail(event)));
  target.addEventListener(MAC_PUSH_TAP_EVENT, (event) => taps.send(detail(event)));
  void bridge.postMessage({ op: 'push.drain' }).then(
    (reply) => {
      const early = (reply ?? {}) as { token?: unknown; error?: unknown; taps?: unknown };
      text(errors, early.error);
      text(tokens, early.token);
      if (Array.isArray(early.taps)) early.taps.forEach(taps.send);
    },
    () => undefined,
  );

  const call = (op: string, extra: Record<string, unknown> = {}) => bridge.postMessage({ op, ...extra });
  const done = async (op: string, extra?: Record<string, unknown>) => void (await call(op, extra));
  return {
    platform: 'apns',
    info: () => call('push.info') as Promise<PushSupportInfo>,
    permission: () => call('push.permission') as Promise<PushPermission>,
    requestPermission: () => call('push.requestPermission') as Promise<PushPermission>,
    register: () => done('push.register'),
    unregister: () => done('push.unregister'),
    onToken: tokens.listen,
    onTokenError: errors.listen,
    onTap: taps.listen,
    setOpenSession: (sessionId) => done('push.setOpenSession', { sessionId }),
  };
}

/** The bridge's push support, or null when the app shell has none. */
export async function detectMacPush(bridge: MacBridge, target: Target = window): Promise<PushNative | null> {
  try {
    await bridge.postMessage({ op: 'push.info' });
  } catch {
    return null;
  }
  return macPush(bridge, target);
}
