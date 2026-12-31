// Keeps each daemon's device list in step with what the person chose on this
// phone: registers where notifications are on (once per app start, and again
// when the token or a choice changes), deletes where they were turned off or
// the server was removed, and tries an unreachable server again later.

import { ApiError } from '../api/errors';
import { deviceWord } from '../lib/platform';
import type { ApiClient } from '../api/http';
import {
  PUSH_KINDS,
  pushApi,
  TOKEN_SUFFIX_LENGTH,
  type PushDevice,
  type PushServerStatus,
  type PushTestResult,
} from '../api/push';
import { getAuthState } from '../store/authState';
import type { KeyValueStore, ServerConfig } from '../store/servers';
import { needsToken, stripToken } from '../store/servers';
import type { TokenVault } from '../store/tokenVault';
import type { PushNative, PushPermission, PushSupportInfo } from './native';
import {
  DEFAULT_PUSH_PREFS,
  loadPushState,
  savePushState,
  type PushRemoval,
  type PushRowMatch,
  type PushServerPrefs,
} from './store';

export const OLD_SERVER_MESSAGE = 'This server is too old for notifications.';

const RETRY_MS = [30_000, 120_000, 600_000, 1_800_000];
/** How long the credentials of a removed, unreachable server are kept. */
const REMOVAL_TTL_MS = 30 * 24 * 3_600_000;
const TOKEN_WAIT_MS = 15_000;
const vaultId = (serverId: string) => `push.${serverId}`;

export interface PushDeps {
  native: PushNative;
  store: KeyValueStore | null;
  vault: TokenVault;
  client: (server: ServerConfig) => { api: ApiClient; release: () => void };
}

/** What the settings page shows for one server. */
export interface PushSnapshot {
  prefs: PushServerPrefs;
  info: PushSupportInfo | null;
  permission: PushPermission;
  /** Why the last registration or token request failed. */
  error: string | null;
}

/**
 * What has to be deleted on `server`, when its switch may have left rows there:
 * the known one, and one a later registration may have made before its answer
 * was lost (a new token makes a new row).
 */
function removalsOf(server: ServerConfig, prefs: PushServerPrefs, forgotten: boolean): PushRemoval[] {
  const { deviceId, unanswered } = prefs;
  const base = { server: stripToken(server), forgotten, since: Date.now() };
  return [...(deviceId ? [{ ...base, deviceId }] : []), ...(unanswered ? [{ ...base, match: unanswered }] : [])];
}

const sameRemoval = (a: PushRemoval, b: PushRemoval) =>
  a.server.id === b.server.id &&
  a.deviceId === b.deviceId &&
  a.match?.appId === b.match?.appId &&
  a.match?.tokenSuffix === b.match?.tokenSuffix;

export class PushController {
  private servers: ServerConfig[] = [];
  /** The saved server list has arrived: before that nothing is known about anyone. */
  private listed = false;
  private token: string | null = null;
  private tokenWaiters: (() => void)[] = [];
  private info: PushSupportInfo | null = null;
  private permission: PushPermission = 'prompt';
  private errors = new Map<string, string>();
  private tokenError: string | null = null;
  /** `serverId` -> what was last registered there during this run. */
  private sent = new Map<string, string>();
  private queue: Promise<void> = Promise.resolve();
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private attempt = 0;
  private listeners = new Set<() => void>();
  private version = 0;
  private starting: Promise<void> | null = null;

  constructor(private readonly deps: PushDeps) {
    deps.native.onToken((token) => {
      this.token = token;
      this.tokenError = null;
      this.tokenWaiters.splice(0).forEach((resolve) => resolve());
      this.emit();
      void this.sync();
    });
    deps.native.onTokenError((message) => {
      this.tokenError = message;
      this.tokenWaiters.splice(0).forEach((resolve) => resolve());
      this.emit();
    });
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getVersion = (): number => this.version;

  private emit(): void {
    this.version += 1;
    for (const listener of this.listeners) listener();
  }

  private state() {
    return loadPushState(this.deps.store);
  }

  private update(change: (state: ReturnType<typeof loadPushState>) => void): void {
    const state = this.state();
    change(state);
    savePushState(this.deps.store, state);
    this.emit();
  }

  snapshot(serverId: string): PushSnapshot {
    return {
      prefs: this.state().servers[serverId] ?? DEFAULT_PUSH_PREFS,
      info: this.info,
      permission: this.permission,
      error: this.errors.get(serverId) ?? this.tokenError,
    };
  }

  /** `serverId` -> machine id, as far as the daemons have told. */
  machineIds(): Record<string, string | undefined> {
    return Object.fromEntries(Object.entries(this.state().servers).map(([id, prefs]) => [id, prefs.machineId]));
  }

  /** Re-reads build support and the system permission; never asks for it. */
  async refresh(): Promise<void> {
    try {
      this.info = await this.deps.native.info();
      this.permission = await this.deps.native.permission();
    } catch {
      this.info = { configured: false, environment: 'production', appId: '' };
    }
    this.emit();
  }

  /** Called with the loaded server list, at app start and whenever it changes. */
  setServers(servers: ServerConfig[]): void {
    this.servers = servers;
    this.listed = true;
    this.starting ??= this.start();
    void this.starting.then(() => this.sync());
  }

  private async start(): Promise<void> {
    await this.refresh();
  }

  private async requestToken(): Promise<void> {
    if (this.token) return;
    this.tokenError = null;
    const arrived = new Promise<void>((resolve) => {
      this.tokenWaiters.push(resolve);
      setTimeout(resolve, TOKEN_WAIT_MS);
    });
    await this.requestNative();
    await arrived;
  }

  /** Asks the phone for a token, noting that there is one to drop later. */
  private async requestNative(): Promise<void> {
    if (!this.state().tokenRequested) this.update((s) => void (s.tokenRequested = true));
    await this.deps.native.register();
  }

  /** The main switch turned on: the only place the system is asked. */
  async enable(serverId: string): Promise<void> {
    await this.refresh();
    if (!this.info?.configured) return;
    if (this.permission !== 'granted') {
      this.permission = await this.deps.native.requestPermission();
      this.emit();
      if (this.permission !== 'granted') return;
    }
    this.errors.delete(serverId);
    this.sent.delete(serverId);
    this.update((s) => {
      // The row an unfinished deletion was looking for is about to be this one.
      s.removals = s.removals.filter((r) => r.deviceId || r.server.id !== serverId);
      s.servers[serverId] = { ...(s.servers[serverId] ?? DEFAULT_PUSH_PREFS), enabled: true };
    });
    await this.requestToken().catch((error: Error) => {
      this.tokenError = error.message;
    });
    await this.sync();
  }

  async disable(serverId: string): Promise<void> {
    const server = this.servers.find((s) => s.id === serverId);
    this.sent.delete(serverId);
    this.errors.delete(serverId);
    this.update((s) => {
      const prefs = s.servers[serverId];
      if (!prefs) return;
      if (server) s.removals.push(...removalsOf(server, prefs, false));
      s.servers[serverId] = { ...prefs, enabled: false, deviceId: undefined, unanswered: undefined };
    });
    await this.sync();
  }

  async configure(serverId: string, patch: Partial<Pick<PushServerPrefs, 'kinds' | 'includeTitle'>>): Promise<void> {
    this.update((s) => {
      s.servers[serverId] = { ...(s.servers[serverId] ?? DEFAULT_PUSH_PREFS), ...patch };
    });
    await this.sync();
  }

  /** The server is being removed from the app: keep just enough to delete the device. */
  async forget(server: ServerConfig): Promise<void> {
    this.servers = this.servers.filter((s) => s.id !== server.id);
    this.sent.delete(server.id);
    this.errors.delete(server.id);
    const prefs = this.state().servers[server.id];
    const removals = prefs ? removalsOf(server, prefs, true) : [];
    const pending = this.state().removals.some((r) => r.server.id === server.id);
    if (removals.length || pending) await this.keepSecrets(server);
    this.update((s) => {
      for (const other of s.removals) if (other.server.id === server.id) other.forgotten = true;
      s.removals.push(...removals);
      delete s.servers[server.id];
    });
    await this.sync();
  }

  /** A copy of a removed server's credentials, kept until its rows are deleted. */
  private async keepSecrets(server: ServerConfig): Promise<void> {
    const id = vaultId(server.id);
    try {
      if (server.relaySecrets) await this.deps.vault.setRelaySecrets(id, server.relaySecrets);
      if (server.token) await this.deps.vault.set(id, server.token, true);
    } catch {
      /* without the copy the delete cannot be repeated after a restart */
    }
  }

  async status(server: ServerConfig): Promise<PushServerStatus> {
    return this.call(server, (api) => api.status());
  }

  async test(server: ServerConfig): Promise<PushTestResult> {
    const deviceId = this.state().servers[server.id]?.deviceId;
    if (!deviceId) throw new Error(`This ${deviceWord()} is not registered with the server yet.`);
    return this.call(server, (api) => api.test(deviceId));
  }

  private async call<T>(server: ServerConfig, run: (api: ReturnType<typeof pushApi>) => Promise<T>): Promise<T> {
    const { api, release } = this.deps.client(server);
    try {
      return await run(pushApi(api));
    } finally {
      release();
    }
  }

  /** One pass at a time; a pass asked for meanwhile runs after it. */
  sync(): Promise<void> {
    this.queue = this.queue.then(() => this.pass()).catch(() => undefined);
    return this.queue;
  }

  private async pass(): Promise<void> {
    if (!this.listed) return;
    clearTimeout(this.retryTimer);
    // No token yet (first run, or the phone was offline): ask; it arrives as an event.
    if (this.needsToken() && !this.token && this.info?.configured) await this.requestNative().catch(() => undefined);
    // Deletions first: a re-added server may register the same row again.
    const removed = await Promise.all(this.state().removals.map((r) => this.delete(r)));
    const added = await Promise.all(this.servers.map((server) => this.register(server)));
    await this.dropToken();
    if ([...removed, ...added].every(Boolean)) {
      this.attempt = 0;
      return;
    }
    // Only the timer's own tries lengthen the wait, not those a person causes.
    const delay = RETRY_MS[Math.min(this.attempt, RETRY_MS.length - 1)]!;
    this.retryTimer = setTimeout(() => {
      this.attempt += 1;
      void this.sync();
    }, delay);
  }

  /** Somewhere is on, or a row can only be found by registering it again. */
  private needsToken(): boolean {
    const { servers, removals } = this.state();
    return Object.values(servers).some((p) => p.enabled) || removals.some((r) => !r.deviceId);
  }

  /** Off everywhere: the phone stops keeping a token. */
  private async dropToken(): Promise<void> {
    if (!this.state().tokenRequested || !this.info?.configured || this.needsToken()) return;
    try {
      await this.deps.native.unregister();
    } catch {
      return; // the flag stays: the next pass tries again
    }
    this.token = null;
    this.update((s) => void (s.tokenRequested = false));
  }

  private async withSecrets(server: ServerConfig, forgotten: boolean): Promise<ServerConfig> {
    if (!forgotten) return this.servers.find((s) => s.id === server.id) ?? server;
    const id = vaultId(server.id);
    if (server.kind === 'relay') {
      return { ...server, relaySecrets: (await this.deps.vault.getRelaySecrets(id)) ?? undefined };
    }
    return { ...server, token: (await this.deps.vault.get(id)) ?? undefined };
  }

  /**
   * A daemon in the app twice (by address and through the relay) has one row for
   * both entries. While one of them is on, the row stays and is registered
   * again, so that it carries that entry's choices.
   */
  private leftToAnother(deviceId: string): boolean {
    const holders = Object.entries(this.state().servers).filter(([, p]) => p.enabled && p.deviceId === deviceId);
    for (const [serverId] of holders) this.sent.delete(serverId);
    return holders.length > 0;
  }

  /** True when there is nothing left to retry for this row. */
  private async delete(removal: PushRemoval): Promise<boolean> {
    const { server: stored, forgotten } = removal;
    let done = Date.now() - removal.since > REMOVAL_TTL_MS;
    // Asked first: leaving a shared row needs no call, so no reachable server.
    if (!done && removal.deviceId) done = this.leftToAnother(removal.deviceId);
    if (!done) {
      try {
        const server = await this.withSecrets(stored, forgotten);
        // Without its credentials nothing the server says would be about this row.
        if (needsToken(server)) return false;
        const deviceId = removal.deviceId ?? (await this.findRow(server, removal.match));
        if (deviceId === null) return false;
        if (deviceId && !this.leftToAnother(deviceId)) await this.call(server, (api) => api.remove(deviceId));
        done = true;
      } catch (error) {
        // Gone already, or the daemon no longer lets this phone in.
        done = error instanceof ApiError && [401, 403, 404].includes(error.status);
      }
    }
    if (!done) return false;
    this.update((s) => {
      s.removals = s.removals.filter((r) => !sameRemoval(r, removal));
    });
    if (forgotten && !this.state().removals.some((r) => r.server.id === stored.id)) {
      await this.deps.vault.remove(vaultId(stored.id)).catch(() => undefined);
    }
    return true;
  }

  /**
   * The id of this phone's row when the registration's answer was lost: the one
   * the daemon lists, if only one can be it, else registered again to learn it.
   * Undefined when it lists none (there is nothing to delete), null while there
   * is no token to register with.
   */
  private async findRow(server: ServerConfig, match: PushRowMatch | undefined): Promise<string | null | undefined> {
    const platform = this.deps.native.platform;
    const { devices } = await this.call(server, (api) => api.status());
    const mine = (devices ?? []).filter(
      (d) => d.platform === platform && d.app_id === match?.appId && d.token_suffix === match?.tokenSuffix,
    );
    if (mine.length === 1) return mine[0]!.id;
    if (devices && mine.length === 0) return undefined;
    const { info, token } = this;
    if (!info?.configured || !token) return null;
    const device = await this.call(server, (api) =>
      api.register({
        platform,
        token,
        app_id: info.appId,
        environment: info.environment,
        include_title: false,
        kinds: [],
      }),
    );
    return device.id;
  }

  /** Whether another enabled entry holds this row. */
  private shared(serverId: string, deviceId: string): boolean {
    return Object.entries(this.state().servers).some(([id, p]) => id !== serverId && p.enabled && p.deviceId === deviceId);
  }

  /**
   * What to send for `serverId`. Entries sharing a row (`rows`) send the same,
   * so it does not matter who was last: every kind one of them wants, and the
   * title only when none of them has it off.
   */
  private choices(serverId: string, rows: (string | undefined)[]) {
    const sharing = Object.entries(this.state().servers)
      .filter(([id, p]) => id === serverId || (p.enabled && p.deviceId !== undefined && rows.includes(p.deviceId)))
      .map(([, p]) => p);
    return {
      include_title: sharing.every((p) => p.includeTitle),
      kinds: PUSH_KINDS.filter((kind) => sharing.some((p) => p.kinds.includes(kind))),
    };
  }

  private async register(server: ServerConfig): Promise<boolean> {
    const prefs = this.state().servers[server.id];
    const info = this.info;
    const token = this.token;
    if (!prefs?.enabled || !info?.configured || !token) return true;
    if (getAuthState(server.id).kind !== 'ok' || needsToken(server)) return true;
    const fingerprintOf = (sent: ReturnType<PushController['choices']>) =>
      JSON.stringify([server.baseUrl, server.relaySecrets?.clientToken, token, sent.kinds, sent.include_title]);
    let choices = this.choices(server.id, [prefs.deviceId]);
    if (this.sent.get(server.id) === fingerprintOf(choices)) return true;
    let posted = false;
    try {
      const device = await this.call(server, async (api) => {
        const { machine_id, devices } = await api.status();
        this.update((s) => {
          const current = s.servers[server.id];
          if (!current) return;
          if (machine_id) current.machineId = machine_id;
          current.unanswered = { appId: info.appId, tokenSuffix: token.slice(-TOKEN_SUFFIX_LENGTH) };
        });
        posted = true;
        // The row this POST will update may be another entry's: merge before sending.
        const mine = (d: PushDevice) =>
          d.platform === this.deps.native.platform &&
          d.app_id === info.appId &&
          d.token_suffix === token.slice(-TOKEN_SUFFIX_LENGTH);
        choices = this.choices(server.id, [this.state().servers[server.id]?.deviceId, devices?.find(mine)?.id]);
        return api.register({
          platform: this.deps.native.platform,
          token,
          app_id: info.appId,
          environment: info.environment,
          device_name: info.deviceName,
          ...choices,
        });
      });
      this.sent.set(server.id, fingerprintOf(choices));
      this.errors.delete(server.id);
      const now = this.state().servers[server.id];
      const stale = now?.deviceId;
      const forgotten = !this.servers.some((s) => s.id === server.id);
      if (forgotten) await this.keepSecrets(server);
      this.update((s) => {
        // The id is known now: nothing has to be searched for on this server.
        s.removals = s.removals.filter((r) => r.deviceId !== device.id && (r.deviceId || r.server.id !== server.id));
        const current = s.servers[server.id];
        // Turned off or removed while the request was on its way: delete it again.
        if (!current?.enabled) {
          s.removals.push({ server: stripToken(server), deviceId: device.id, forgotten, since: Date.now() });
        } else {
          current.deviceId = device.id;
          current.unanswered = undefined;
          if (stale && stale !== device.id) {
            s.removals.push({ server: stripToken(server), deviceId: stale, forgotten: false, since: Date.now() });
          }
        }
      });
      // A row left by the previous token goes on the next pass. One that turns out
      // to be shared is corrected there too; unchanged entries send nothing.
      if (this.shared(server.id, device.id) || this.state().removals.some((r) => r.server.id === server.id)) void this.sync();
      return true;
    } catch (error) {
      const status = error instanceof ApiError ? error.status : 0;
      // A refusal is an answer: no row was made. Silence or a 5xx says nothing.
      if (posted && status >= 400 && status < 500) {
        this.update((s) => {
          const current = s.servers[server.id];
          if (current) current.unanswered = undefined;
        });
      }
      this.errors.set(server.id, status === 404 ? OLD_SERVER_MESSAGE : (error as Error).message);
      this.emit();
      // Only an unreachable or failing server is worth another try on a timer.
      return status !== 0 && status !== 429 && status < 500;
    }
  }

  dispose(): void {
    clearTimeout(this.retryTimer);
  }
}
