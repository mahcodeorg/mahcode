// Bearer-token storage, kept apart from the (plain) server list.
//
// A vault combines a *persistent* backend (Android Keystore-backed secure
// storage on native, localStorage on web) with an *ephemeral* one (process
// memory on native, sessionStorage on web). "Remember token on this device"
// picks which one a token lands in; it is always removed from the other.
// Token values are never logged.

import type { KeyValueStore, RelaySecrets } from './servers';

/** Minimal async key/value backend. */
export interface AsyncKeyValue {
  getItem(key: string): Promise<string | null>;
  setItem(key: string, value: string): Promise<void>;
  removeItem(key: string): Promise<void>;
}

export interface TokenVault {
  get(serverId: string): Promise<string | null>;
  /** Rejects when the token could not be written. */
  set(serverId: string, token: string, remember: boolean): Promise<void>;
  remove(serverId: string): Promise<void>;
  /** Relay secrets (`{clientToken, devicePrivateKey}`), always persistent. */
  getRelaySecrets(serverId: string): Promise<RelaySecrets | null>;
  /** Rejects when the secrets could not be written. */
  setRelaySecrets(serverId: string, secrets: RelaySecrets): Promise<void>;
}

export const TOKEN_KEY_PREFIX = 'mahcode.token.v1.';
export const RELAY_KEY_PREFIX = 'mahcode.relay.v1.';

const keyFor = (serverId: string) => TOKEN_KEY_PREFIX + serverId;
const relayKeyFor = (serverId: string) => RELAY_KEY_PREFIX + serverId;

function parseRelaySecrets(raw: string | null): RelaySecrets | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as Record<string, unknown>;
    if (typeof value.clientToken !== 'string' || typeof value.devicePrivateKey !== 'string') return null;
    return { clientToken: value.clientToken, devicePrivateKey: value.devicePrivateKey };
  } catch {
    return null;
  }
}

/** Wraps a synchronous Web Storage-like store; `null` behaves as always empty. */
export function asyncStore(store: KeyValueStore | null): AsyncKeyValue {
  return {
    getItem: async (key) => store?.getItem(key) ?? null,
    setItem: async (key, value) => {
      if (!store) throw new Error('storage unavailable');
      store.setItem(key, value);
    },
    removeItem: async (key) => store?.removeItem(key),
  };
}

/** Process-lifetime map: tokens vanish when the app or tab is closed. */
export function memoryBackend(): AsyncKeyValue {
  const map = new Map<string, string>();
  return {
    getItem: async (key) => map.get(key) ?? null,
    setItem: async (key, value) => void map.set(key, value),
    removeItem: async (key) => void map.delete(key),
  };
}

async function quietGet(backend: AsyncKeyValue, key: string): Promise<string | null> {
  try {
    return await backend.getItem(key);
  } catch {
    return null;
  }
}

async function quietRemove(backend: AsyncKeyValue, key: string): Promise<void> {
  try {
    await backend.removeItem(key);
  } catch {
    /* best effort */
  }
}

export function createTokenVault(persistent: AsyncKeyValue, ephemeral: AsyncKeyValue): TokenVault {
  return {
    async get(serverId) {
      const key = keyFor(serverId);
      return (await quietGet(ephemeral, key)) ?? (await quietGet(persistent, key));
    },
    async set(serverId, token, remember) {
      const key = keyFor(serverId);
      const [target, other] = remember ? [persistent, ephemeral] : [ephemeral, persistent];
      await target.setItem(key, token);
      await quietRemove(other, key);
    },
    async remove(serverId) {
      const key = keyFor(serverId);
      const relayKey = relayKeyFor(serverId);
      await Promise.all([
        quietRemove(ephemeral, key),
        quietRemove(persistent, key),
        quietRemove(ephemeral, relayKey),
        quietRemove(persistent, relayKey),
      ]);
    },
    async getRelaySecrets(serverId) {
      return parseRelaySecrets(await quietGet(persistent, relayKeyFor(serverId)));
    },
    async setRelaySecrets(serverId, secrets) {
      const value = JSON.stringify({ clientToken: secrets.clientToken, devicePrivateKey: secrets.devicePrivateKey });
      await persistent.setItem(relayKeyFor(serverId), value);
    },
  };
}
