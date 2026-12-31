// A phone and some daemons for the push tests.

import { ApiError } from '../api/errors';
import type { ApiClient } from '../api/http';
import type { PushRegistration } from '../api/push';
import { memoryStore, type ServerConfig } from '../store/servers';
import { createTokenVault, memoryBackend } from '../store/tokenVault';
import { PushController, type PushDeps } from './controller';
import type { PushNative, PushPermission } from './native';

export class FakePhone implements PushNative {
  platform = 'apns' as const;
  configured = true;
  state: PushPermission = 'prompt';
  answer: PushPermission = 'granted';
  token = 'token-1';
  asked = 0;
  registered = 0;
  private tokenListener: (token: string) => void = () => undefined;

  info = async () => ({
    configured: this.configured,
    environment: 'sandbox' as const,
    appId: 'dev.mahcode.app',
    deviceName: 'Test phone',
  });
  permission = async () => this.state;
  requestPermission = async () => {
    this.asked += 1;
    this.state = this.answer;
    return this.state;
  };
  register = async () => {
    this.registered += 1;
    this.tokenListener(this.token);
  };
  unregistered = 0;
  unregister = async () => {
    this.unregistered += 1;
  };
  onToken = (listener: (token: string) => void) => void (this.tokenListener = listener);
  onTokenError = () => undefined;
  onTap = () => undefined;
  setOpenSession = async () => undefined;
  rotate(token: string) {
    this.token = token;
    this.tokenListener(token);
  }
}

/** One daemon: its device rows by id, keyed like the real one by platform and token. */
export class FakeDaemon {
  online = true;
  old = false;
  rows = new Map<string, PushRegistration>();
  posts = 0;
  /** Every registration that arrived, in order. */
  received: PushRegistration[] = [];
  /** Shared by the daemons of a test: real ids never repeat between daemons. */
  constructor(private readonly ids = { next: 1 }) {}
  machineId: string | null = null;
  /** Registrations are stored, but their answers never arrive. */
  loseAnswer = false;
  list() {
    return [...this.rows].map(([id, r]) => ({ id, platform: r.platform, app_id: r.app_id, token_suffix: r.token.slice(-6) }));
  }

  async request(method: string, path: string, body?: unknown): Promise<unknown> {
    if (!this.online) throw new ApiError('Cannot reach server (network error)', 0);
    if (this.old) throw new ApiError('404', 404);
    if (method === 'GET') return { available: true, reason: null, machine_id: this.machineId, devices: this.list() };
    if (path.endsWith('/test')) return { status: 'sent' };
    if (method === 'DELETE') {
      if (!this.rows.delete(path.split('/').pop()!)) throw new ApiError('404', 404);
      return undefined;
    }
    this.posts += 1;
    const row = body as PushRegistration;
    this.received.push(row);
    const existing = [...this.rows].find(([, r]) => r.platform === row.platform && r.token === row.token)?.[0];
    const id = existing ?? `device-${this.ids.next++}`;
    this.rows.set(id, row);
    if (this.loseAnswer) {
      throw new ApiError('Cannot reach server (network error)', 0);
    }
    return { id };
  }

  tokens(): string[] {
    return [...this.rows.values()].map((r) => r.token);
  }
}

export function relayServer(id: string): ServerConfig {
  return {
    id,
    name: id,
    baseUrl: `https://relay.example/v1/connect/machine-${id}`,
    kind: 'relay',
    relay: { relayUrl: 'https://relay.example', machineId: `machine-${id}`, daemonKey: 'k', deviceId: 'd' },
    relaySecrets: { clientToken: `secret-${id}`, devicePrivateKey: 'p' },
  };
}

export function pushWorld() {
  const phone = new FakePhone();
  const ids = { next: 1 };
  const daemons: Record<string, FakeDaemon> = { a: new FakeDaemon(ids), b: new FakeDaemon(ids) };
  const store = memoryStore();
  const vault = createTokenVault(memoryBackend(), memoryBackend());
  const client: PushDeps['client'] = (server) => ({
    api: {
      workspaceClient: () => ({
        request: (method: string, path: string, body?: unknown) => {
          // Without its credentials a removed server cannot be called.
          if (!server.relaySecrets) return Promise.reject(new ApiError('Pairing data is missing', 0));
          return daemons[server.id]!.request(method, path, body);
        },
      }),
    } as unknown as ApiClient,
    release: () => undefined,
  });
  const make = () => new PushController({ native: phone, store, vault, client });
  return { phone, daemons, store, vault, make, a: relayServer('a'), b: relayServer('b') };
}
