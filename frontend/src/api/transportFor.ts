// Picks the transport for a server entry and keeps one relay channel per
// server (design §8.2/§8.3: created on first use, kept while the server is
// selected, released when the user leaves or deletes it).

import { RelayChannel } from '../relay/channel';
import { fromBase64 } from '../relay/b64';
import { keyPairFromPrivate } from '../relay/noise';
import type { WebSocketFactory } from '../relay/secureSocket';
import { RELAY_REVOKED_MESSAGE } from '../store/authState';
import type { ServerConfig } from '../store/servers';
import { ApiError } from './errors';
import { ApiClient } from './http';
import { RelayTransport } from './relayTransport';
import { DirectTransport, type Transport, type VirtualSocket } from './transport';

export const MISSING_PAIRING_MESSAGE = 'Pairing data for this server is missing on this device. Pair again.';

interface Entry {
  fingerprint: string;
  transport: RelayTransport;
}

const relayTransports = new Map<string, Entry>();
let factoryOverride: WebSocketFactory | undefined;

/** Tests: route relay channels through a fake WebSocket. */
export function setRelaySocketFactory(factory: WebSocketFactory | undefined): void {
  factoryOverride = factory;
}

/** A relay entry whose secrets are gone: every call fails without network. */
class UnavailableTransport implements Transport {
  readonly kind = 'relay' as const;
  readonly rejectedMessage = RELAY_REVOKED_MESSAGE;

  async request(): Promise<never> {
    throw new ApiError(MISSING_PAIRING_MESSAGE, 0);
  }

  openSocket(): VirtualSocket {
    throw new Error(MISSING_PAIRING_MESSAGE);
  }
}

export function transportFor(server: ServerConfig): Transport {
  if (server.kind !== 'relay') return new DirectTransport(server);
  const { relay, relaySecrets } = server;
  if (!relay || !relaySecrets) return new UnavailableTransport();
  // Re-pairing replaces the token/key under the same id: rebuild the channel.
  const fingerprint = [relay.relayUrl, relay.machineId, relay.daemonKey, relaySecrets.clientToken].join('|');
  const existing = relayTransports.get(server.id);
  if (existing?.fingerprint === fingerprint) return existing.transport;
  existing?.transport.dispose();
  let transport: RelayTransport;
  try {
    const channel = new RelayChannel({
      relayUrl: relay.relayUrl,
      machineId: relay.machineId,
      daemonKey: fromBase64(relay.daemonKey),
      deviceKey: keyPairFromPrivate(fromBase64(relaySecrets.devicePrivateKey)),
      clientToken: relaySecrets.clientToken,
      authKey: server.id,
      factory: factoryOverride,
    });
    transport = new RelayTransport(channel);
  } catch {
    relayTransports.delete(server.id);
    return new UnavailableTransport();
  }
  relayTransports.set(server.id, { fingerprint, transport });
  return transport;
}

export function apiClientFor(server: ServerConfig): ApiClient {
  return new ApiClient(server, transportFor(server));
}

/**
 * A client for background work on a server that may not be the selected one:
 * it shares the server's open relay channel, or else uses a private channel
 * that `release` closes again.
 */
export function borrowApiClient(server: ServerConfig): { api: ApiClient; release: () => void } {
  if (server.kind !== 'relay' || relayTransports.has(server.id)) {
    return { api: apiClientFor(server), release: () => undefined };
  }
  const transport = transportFor(server);
  relayTransports.delete(server.id);
  return {
    api: new ApiClient(server, transport),
    release: () => {
      if (transport instanceof RelayTransport) transport.dispose();
    },
  };
}

/** Closes the relay channel of `serverId`, if any. */
export function releaseTransport(serverId: string): void {
  relayTransports.get(serverId)?.transport.dispose();
  relayTransports.delete(serverId);
}
