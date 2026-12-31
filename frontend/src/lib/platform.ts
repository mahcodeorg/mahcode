// Which shell the UI runs in.
//
// - 'android' / 'ios': the Capacitor phone apps (native plugins: secure
//   storage, QR scanner, App deep links).
// - 'macos': the native macOS thin client (`macos/`), a WKWebView that exposes
//   the `mahcodeMac` script-message bridge (Keychain storage, external links,
//   buffered `mahcode://pair` links, push). No Capacitor plugins exist there.
// - 'web': a plain browser (daemon-served UI or Vite dev server).

import { Capacitor } from '@capacitor/core';

export type Platform = 'android' | 'ios' | 'macos' | 'web';

/** Name of the WKScriptMessageHandlerWithReply registered by the macOS app. */
export const MAC_BRIDGE_NAME = 'mahcodeMac';

/** `postMessage` resolves with the native reply and rejects with its error. */
export interface MacBridge {
  postMessage(message: Record<string, unknown>): Promise<unknown>;
}

interface WebkitWindow {
  webkit?: { messageHandlers?: Record<string, MacBridge | undefined> };
}

/** The macOS native bridge, or null outside the macOS app. */
export function macBridge(): MacBridge | null {
  try {
    if (typeof window === 'undefined') return null;
    const handler = (window as unknown as WebkitWindow).webkit?.messageHandlers?.[MAC_BRIDGE_NAME];
    return handler && typeof handler.postMessage === 'function' ? handler : null;
  } catch {
    return null;
  }
}

/** True inside a Capacitor phone app (native plugins available). */
export function isCapacitorNative(): boolean {
  try {
    return Capacitor.isNativePlatform();
  } catch {
    return false;
  }
}

export function currentPlatform(): Platform {
  if (isCapacitorNative()) return Capacitor.getPlatform() === 'ios' ? 'ios' : 'android';
  if (macBridge()) return 'macos';
  return 'web';
}

/** What the person holds or sits at, for texts about this device. */
export function deviceWord(): 'Mac' | 'phone' {
  return currentPlatform() === 'macos' ? 'Mac' : 'phone';
}

/** Whether tokens can live in OS-protected storage (Keystore / Keychain). */
export function hasSecureStorage(): boolean {
  return currentPlatform() !== 'web';
}
