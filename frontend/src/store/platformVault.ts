// Picks the token vault for the running platform.
//
// - Android (Capacitor native): tokens live in `@aparajita/capacitor-secure-storage`,
//   which encrypts values with an AES-GCM key held in the Android Keystore and
//   stores only ciphertext in app-private SharedPreferences.
// - Web (served by the daemon): localStorage when remembered, otherwise
//   sessionStorage, so the token is re-prompted after the tab closes.

import { Capacitor } from '@capacitor/core';
import { SecureStorage } from '@aparajita/capacitor-secure-storage';
import { browserStore, type KeyValueStore } from './servers';
import { asyncStore, createTokenVault, memoryBackend, type AsyncKeyValue, type TokenVault } from './tokenVault';

export function isNativePlatform(): boolean {
  try {
    return Capacitor.isNativePlatform();
  } catch {
    return false;
  }
}

/** Default for the "Remember token on this device" checkbox. */
export function defaultRememberToken(): boolean {
  return isNativePlatform();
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

let vault: TokenVault | null = null;

export function platformVault(): TokenVault {
  vault ??= isNativePlatform()
    ? createTokenVault(secureBackend, memoryBackend())
    : createTokenVault(asyncStore(browserStore()), asyncStore(sessionStore()));
  return vault;
}
