// Picks the token vault for the running platform.
//
// - Android (Capacitor native): tokens live in `@aparajita/capacitor-secure-storage`,
//   which encrypts values with an AES-GCM key held in the Android Keystore and
//   stores only ciphertext in app-private SharedPreferences.
// - macOS app (`macos/`): tokens live in the macOS Keychain (generic password,
//   service `dev.mahcode.app`, this device only) via the `mahcodeMac` bridge.
// - Web (served by the daemon): localStorage when remembered, otherwise
//   sessionStorage, so the token is re-prompted after the tab closes.

import { SecureStorage } from '@aparajita/capacitor-secure-storage';
import { currentPlatform, hasSecureStorage, isCapacitorNative, macBridge, type MacBridge } from '../lib/platform';
import { browserStore, type KeyValueStore } from './servers';
import { asyncStore, createTokenVault, memoryBackend, type AsyncKeyValue, type TokenVault } from './tokenVault';

/** True inside the Capacitor Android app only (not the macOS app). */
export function isNativePlatform(): boolean {
  return isCapacitorNative();
}

/** Default for the "Remember token on this device" checkbox. */
export function defaultRememberToken(): boolean {
  return hasSecureStorage();
}

function sessionStore(): KeyValueStore | null {
  try {
    return typeof window === 'undefined' ? null : window.sessionStorage;
  } catch {
    return null;
  }
}

const secureBackend: AsyncKeyValue = {
  getItem: (key) => SecureStorage.getItem(key),
  setItem: (key, value) => SecureStorage.setItem(key, value),
  removeItem: (key) => SecureStorage.removeItem(key),
};

/** Keychain-backed store behind the macOS app's `mahcodeMac` bridge. */
export function keychainBackend(bridge: MacBridge): AsyncKeyValue {
  return {
    getItem: async (key) => {
      const value = await bridge.postMessage({ op: 'storage.get', key });
      return typeof value === 'string' ? value : null;
    },
    setItem: async (key, value) => void (await bridge.postMessage({ op: 'storage.set', key, value })),
    removeItem: async (key) => void (await bridge.postMessage({ op: 'storage.remove', key })),
  };
}

let vault: TokenVault | null = null;

export function platformVault(): TokenVault {
  if (vault) return vault;
  const bridge = currentPlatform() === 'macos' ? macBridge() : null;
  if (isCapacitorNative()) vault = createTokenVault(secureBackend, memoryBackend());
  else if (bridge) vault = createTokenVault(keychainBackend(bridge), memoryBackend());
  else vault = createTokenVault(asyncStore(browserStore()), asyncStore(sessionStore()));
  return vault;
}
