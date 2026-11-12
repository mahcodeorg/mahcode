// Async server repository: plain metadata in localStorage, tokens and relay
// secrets (`mahcode.relay.v1.<id>`, design §8.1) in a vault.
//
// `loadAll` also migrates the plaintext tokens older builds kept inside the
// server list: each one is written to the vault (remembered, matching the old
// behavior) and only after *every* write succeeded is the list rewritten
// without tokens, so a failing vault never loses a token.

import { loadServers, saveServers, stripToken, type KeyValueStore, type ServerConfig } from './servers';
import type { TokenVault } from './tokenVault';

export interface ServerRepo {
  /** Loads servers with their tokens attached (when available). */
  loadAll(): Promise<ServerConfig[]>;
  /**
   * Saves the list and syncs the token of `changed` to the vault. Resolves
   * `false` when the token could not be stored (it then lives in memory only).
   */
  persist(servers: ServerConfig[], changed?: ServerConfig): Promise<boolean>;
  /** Deletes a server's token from every backend. */
  forget(serverId: string): Promise<void>;
}

async function migrateLegacyTokens(
  meta: KeyValueStore | null,
  vault: TokenVault,
  stored: ServerConfig[],
): Promise<ServerConfig[]> {
  if (!stored.some((s) => s.token)) return stored;
  let allMigrated = true;
  const migrated: ServerConfig[] = [];
  for (const server of stored) {
    if (!server.token) {
      migrated.push(server);
      continue;
    }
    try {
      await vault.set(server.id, server.token, true);
      migrated.push({ ...stripToken(server), rememberToken: true, hasToken: true });
    } catch {
      allMigrated = false;
      migrated.push(server);
    }
  }
  if (allMigrated) saveServers(meta, migrated);
  return migrated;
}

export function createServerRepo(meta: KeyValueStore | null, vault: TokenVault): ServerRepo {
  return {
    async loadAll() {
      const stored = await migrateLegacyTokens(meta, vault, loadServers(meta));
      return Promise.all(
        stored.map(async (server) => {
          if (server.kind === 'relay') {
            const relaySecrets = await vault.getRelaySecrets(server.id);
            return relaySecrets ? { ...server, relaySecrets } : server;
          }
          if (server.token || !server.hasToken) return server;
          const token = await vault.get(server.id);
          return token ? { ...server, token } : server;
        }),
      );
    },

    async persist(servers, changed) {
      saveServers(meta, servers);
      if (!changed) return true;
      try {
        if (changed.kind === 'relay') {
          if (changed.relaySecrets) await vault.setRelaySecrets(changed.id, changed.relaySecrets);
          return true;
        }
        if (changed.token) await vault.set(changed.id, changed.token, Boolean(changed.rememberToken));
        else if (!changed.hasToken) await vault.remove(changed.id);
        return true;
      } catch {
        return false;
      }
    },

    async forget(serverId) {
      await vault.remove(serverId);
    },
  };
}
