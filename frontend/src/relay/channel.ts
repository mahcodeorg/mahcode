// One end-to-end encrypted channel to a daemon through the relay (design §8.3).
//
// Opens `wss://<relay>/v1/connect/<mid>` on demand, runs Noise IK as the
// initiator, waits for the daemon's `hello`, then multiplexes HTTP requests and
// virtual WebSockets (§5). After a close the next demand reconnects (with a
// fresh handshake) once the backoff delay has passed. Relay close codes map to
// the auth state store: 4401/4403 → token rejected ("pair again"), 4429 →
// throttled. In-flight HTTP requests fail with `ApiError(0, 'Connection lost')`
// and are never retried; virtual sockets see close 1006 so their owner reopens.

import { ApiError, authBlockedError } from '../api/errors';
import { WAKE_RETRY_MS, WAKE_WINDOW_MS } from '../api/wake';
import {
  DEFAULT_RETRY_AFTER_S,
  RELAY_REVOKED_MESSAGE,
  markThrottled,
  markTokenRejected,
  throttledMessage,
} from '../store/authState';
import type { InnerMessage } from './framing';
import { prologueFor, type KeyPair } from './noise';
import { SecureSocket, relaySocketUrl, type WebSocketFactory } from './secureSocket';
import { RelayVirtualSocket } from './virtualSocket';

export const PING_INTERVAL_MS = 25_000;
export const IDLE_TIMEOUT_MS = 75_000;
export const HANDSHAKE_TIMEOUT_MS = 15_000;
const BASE_BACKOFF_MS = 500;
const MAX_BACKOFF_MS = 15_000;
const OFFLINE_MAX_BACKOFF_MS = 60_000;
const BUSY_MIN_BACKOFF_MS = 5_000;
/** Shorter limits for the first attempts after a wake; slow networks get the full one next. */
export const WAKE_HANDSHAKE_TIMEOUTS_MS = [3_500, 8_000];
/** A wake skips the "machine offline" wait at most this often. */
export const OFFLINE_WAKE_RESET_MS = 10_000;
/** An attempt younger than this was started by this wake: keep it. */
const FRESH_ATTEMPT_MS = 500;

export interface RelayChannelOptions {
  relayUrl: string;
  machineId: string;
  /** Daemon static public key (from the pairing link). */
  daemonKey: Uint8Array;
  deviceKey: KeyPair;
  clientToken: string;
  /** Key into the auth state store (the server id). */
  authKey: string;
  factory?: WebSocketFactory;
}

export type HttpResponseMessage = Extract<InnerMessage, { t: 'http_response' }>;
type HttpRequest = Omit<Extract<InnerMessage, { t: 'http_request' }>, 't' | 'id'>;

interface Pending {
  resolve(response: HttpResponseMessage): void;
  reject(error: Error): void;
}

interface Waiter {
  resolve(): void;
  reject(error: Error): void;
}

/** Human text for a failed connection attempt. */
export function closeMessage(code: number): string {
  if (code === 4503) return 'Machine is offline (relay has no tunnel to it)';
  if (code === 4409) return 'Relay is busy — too many connections';
  if (code === 4400) return 'Relay protocol error';
  return 'Cannot reach relay';
}

export class RelayChannel {
  private secure: SecureSocket | null = null;
  private ready = false;
  private disposed = false;
  private waiters: Waiter[] = [];
  private readonly pending = new Map<number, Pending>();
  private readonly sockets = new Map<number, RelayVirtualSocket>();
  private nextId = 1;
  private failures = 0;
  private nextAttemptAt = 0;
  private attemptStartedAt = 0;
  /** End of the quick-retry window that follows a wake. */
  private quickUntil = 0;
  private quickAttempts = 0;
  /** The relay said it is busy: no wake shortens this wait. */
  private busyUntil = 0;
  private offline = false;
  private offlineResetAt = -Infinity;
  private connectTimer: ReturnType<typeof setTimeout> | null = null;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private handshakeTimer: ReturnType<typeof setTimeout> | null = null;
  private lastInbound = 0;
  machineName: string | null = null;
  deviceId: string | null = null;

  constructor(private readonly options: RelayChannelOptions) {}

  get isReady(): boolean {
    return this.ready;
  }

  /**
   * Close an established channel that received nothing for `silentMs` (dead
   * after a suspend or network change); the next demand reconnects.
   */
  resetIfSilent(silentMs: number): void {
    if (this.ready && Date.now() - this.lastInbound >= silentMs) this.drop();
  }

  /**
   * The app woke or the network returned. Forget the backoff and restart an
   * unfinished handshake; with `replace` also drop an established channel
   * (in-flight requests fail, they are never resent).
   */
  wake(replace: boolean): void {
    if (this.disposed || authBlockedError(this.options.authKey, Date.now(), RELAY_REVOKED_MESSAGE)) return;
    const now = Date.now();
    this.quickUntil = now + WAKE_WINDOW_MS;
    this.quickAttempts = 0;
    if (!this.offline) {
      this.failures = 0;
      this.nextAttemptAt = this.busyUntil;
    } else if (now - this.offlineResetAt >= OFFLINE_WAKE_RESET_MS) {
      this.offlineResetAt = now;
      this.nextAttemptAt = this.busyUntil;
    }
    if (this.ready) {
      if (replace) this.drop();
      return;
    }
    if (this.secure) {
      if (now - this.attemptStartedAt < FRESH_ATTEMPT_MS) return;
      const stale = this.secure;
      this.secure = null;
      stale.close(1000, 'superseded');
      if (this.handshakeTimer) clearTimeout(this.handshakeTimer);
      this.handshakeTimer = null;
    } else if (this.connectTimer) {
      clearTimeout(this.connectTimer);
      this.connectTimer = null;
    }
    if (this.waiters.length > 0) this.scheduleConnect();
  }

  /** Resolves once the channel is established (connecting if needed). */
  ensureReady(): Promise<void> {
    if (this.disposed) return Promise.reject(new ApiError('Connection closed', 0));
    const blocked = authBlockedError(this.options.authKey, Date.now(), RELAY_REVOKED_MESSAGE);
    if (blocked) return Promise.reject(blocked);
    if (this.ready) return Promise.resolve();
    return new Promise<void>((resolve, reject) => {
      this.waiters.push({ resolve, reject });
      if (!this.secure && !this.connectTimer) this.scheduleConnect();
    });
  }

  async request(request: HttpRequest, signal?: AbortSignal): Promise<HttpResponseMessage> {
    await this.ensureReady();
    if (signal?.aborted) throw new Error('aborted');
    const id = this.nextId++;
    return new Promise<HttpResponseMessage>((resolve, reject) => {
      const onAbort = () => {
        if (!this.pending.delete(id)) return;
        this.send({ t: 'cancel', id });
        reject(new Error('aborted'));
      };
      this.pending.set(id, {
        resolve: (response) => {
          signal?.removeEventListener('abort', onAbort);
          resolve(response);
        },
        reject: (error) => {
          signal?.removeEventListener('abort', onAbort);
          reject(error);
        },
      });
      signal?.addEventListener('abort', onAbort);
      if (!this.send({ t: 'http_request', id, ...request })) {
        this.pending.delete(id);
        reject(new ApiError('Connection lost', 0));
      }
    });
  }

  /** A WebSocket-like handle for `path`, opened once the channel is ready. */
  openSocket(path: string, protocols: string[]): RelayVirtualSocket {
    const socket = new RelayVirtualSocket(
      (message) => this.send(message),
      (id) => this.sockets.delete(id),
    );
    this.ensureReady().then(
      () => {
        if (socket.readyState >= 2) return;
        const id = this.nextId++;
        socket.attach(id);
        this.sockets.set(id, socket);
        if (!this.send({ t: 'ws_open', id, path, protocols })) {
          this.sockets.delete(id);
          socket.closed(1006, '');
        }
      },
      () => socket.closed(1006, ''),
    );
    return socket;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    if (this.connectTimer) clearTimeout(this.connectTimer);
    this.connectTimer = null;
    this.secure?.close(1000, 'client_closed');
    this.secure = null;
    this.onClosed(1000, '');
  }

  private scheduleConnect(): void {
    const delay = Math.max(0, this.nextAttemptAt - Date.now());
    this.connectTimer = setTimeout(() => {
      this.connectTimer = null;
      this.connect();
    }, delay);
  }

  /** Abandon a connection we believe is dead. Deliberate, so no backoff. */
  private drop(): void {
    const stale = this.secure;
    if (!stale) return;
    this.secure = null;
    stale.close(4000, 'silent');
    this.teardownLink();
    this.rejectWaiters(new ApiError('Connection lost', 0));
  }

  private send(message: InnerMessage): boolean {
    return this.secure?.send(message) ?? false;
  }

  private connect(): void {
    if (this.disposed || this.secure) return;
    const { relayUrl, machineId, clientToken, deviceKey, daemonKey, factory } = this.options;
    this.lastInbound = Date.now();
    this.attemptStartedAt = Date.now();
    const timeout =
      (Date.now() < this.quickUntil ? WAKE_HANDSHAKE_TIMEOUTS_MS[this.quickAttempts++] : undefined) ??
      HANDSHAKE_TIMEOUT_MS;
    const secure = new SecureSocket(
      {
        url: relaySocketUrl(relayUrl, `/v1/connect/${machineId}`),
        protocols: ['mahcode-relay.v1', `mahcode-relay.token.${clientToken}`],
        prologue: prologueFor(machineId, 'connect'),
        staticKey: deviceKey,
        remoteStatic: daemonKey,
        factory,
      },
      {
        // A large response on a slow link is alive long before it is complete.
        onChunk: () => {
          this.lastInbound = Date.now();
        },
        onMessage: (message) => this.receive(message as InnerMessage),
        onClose: (code, reason) => {
          if (this.secure !== secure) return;
          this.secure = null;
          this.onClosed(code, reason);
        },
      },
    );
    this.secure = secure;
    this.handshakeTimer = setTimeout(() => secure.close(4400, 'handshake_timeout'), timeout);
  }

  private receive(message: InnerMessage): void {
    if (!this.ready) {
      if (message.t !== 'hello') return;
      if (message.v !== 1) {
        this.secure?.close(4400, 'unsupported_version');
        return;
      }
      this.onReady(message);
      return;
    }
    switch (message.t) {
      case 'http_response': {
        const pending = this.pending.get(message.id);
        this.pending.delete(message.id);
        pending?.resolve(message);
        break;
      }
      case 'ws_opened':
        this.sockets.get(message.id)?.opened();
        break;
      case 'ws_message': {
        const socket = this.sockets.get(message.id);
        if (!socket) break;
        if (typeof message.text === 'string') socket.message(message.text);
        if (typeof message.binary_b64 === 'string') {
          const bin = atob(message.binary_b64);
          const bytes = new Uint8Array(bin.length);
          for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
          socket.message(bytes);
        }
        break;
      }
      case 'ws_close': {
        const socket = this.sockets.get(message.id);
        this.sockets.delete(message.id);
        socket?.closed(message.code, message.reason ?? '');
        break;
      }
      case 'error':
        this.protocolError(message);
        break;
      default:
        break; // pong, reserved and unknown messages
    }
  }

  private protocolError(message: Extract<InnerMessage, { t: 'error' }>): void {
    if (message.id === undefined) return;
    const pending = this.pending.get(message.id);
    if (pending) {
      this.pending.delete(message.id);
      const status = message.code === 'too_many_requests' ? 503 : 0;
      pending.reject(new ApiError(`Relay: ${message.message || message.code}`, status));
    }
    const socket = this.sockets.get(message.id);
    if (socket) {
      this.sockets.delete(message.id);
      socket.closed(1013, message.code);
    }
  }

  private onReady(hello: Extract<InnerMessage, { t: 'hello' }>): void {
    if (this.handshakeTimer) clearTimeout(this.handshakeTimer);
    this.handshakeTimer = null;
    this.ready = true;
    this.failures = 0;
    this.offline = false;
    this.machineName = hello.machine_name;
    this.deviceId = hello.device_id;
    this.pingTimer = setInterval(() => {
      if (Date.now() - this.lastInbound > IDLE_TIMEOUT_MS) {
        this.secure?.close(4000, 'idle');
        return;
      }
      this.send({ t: 'ping', nonce: String(Date.now() % 1e12) });
    }, PING_INTERVAL_MS);
    const waiters = this.waiters;
    this.waiters = [];
    for (const waiter of waiters) waiter.resolve();
  }

  private onClosed(code: number, reason: string): void {
    this.teardownLink();
    this.rejectWaiters(this.mapClose(code, reason));
  }

  /** Ends everything carried by the connection that just went away. */
  private teardownLink(): void {
    this.ready = false;
    if (this.pingTimer) clearInterval(this.pingTimer);
    if (this.handshakeTimer) clearTimeout(this.handshakeTimer);
    this.pingTimer = null;
    this.handshakeTimer = null;
    for (const pending of this.pending.values()) pending.reject(new ApiError('Connection lost', 0));
    this.pending.clear();
    const sockets = [...this.sockets.values()];
    this.sockets.clear();
    for (const socket of sockets) socket.closed(1006, '');
  }

  private rejectWaiters(error: ApiError): void {
    const waiters = this.waiters;
    this.waiters = [];
    for (const waiter of waiters) waiter.reject(error);
  }

  /** Records auth effects and the backoff for `code`; returns the error for waiting callers. */
  private mapClose(code: number, reason: string): ApiError {
    const now = Date.now();
    if (this.disposed) return new ApiError('Connection closed', 0);
    if (code === 4401 || code === 4403) {
      markTokenRejected(this.options.authKey);
      return new ApiError(RELAY_REVOKED_MESSAGE, 401);
    }
    if (code === 4429) {
      const match = /retry_after=(\d+)/.exec(reason);
      const seconds = match ? Number(match[1]) : DEFAULT_RETRY_AFTER_S;
      const until = now + (seconds > 0 ? seconds : DEFAULT_RETRY_AFTER_S) * 1000;
      markThrottled(this.options.authKey, until);
      return new ApiError(throttledMessage(until, now), 429);
    }
    this.failures += 1;
    const cap = code === 4503 ? OFFLINE_MAX_BACKOFF_MS : MAX_BACKOFF_MS;
    const base = Math.min(cap, BASE_BACKOFF_MS * 2 ** Math.min(this.failures - 1, 8));
    let delay = base / 2 + Math.random() * (base / 2);
    this.offline = code === 4503;
    if (code === 4409) {
      delay = Math.max(delay, BUSY_MIN_BACKOFF_MS);
      this.busyUntil = now + delay;
    } else if (!this.offline && now < this.quickUntil) {
      delay = Math.min(delay, WAKE_RETRY_MS[WAKE_RETRY_MS.length - 1]!);
    }
    this.nextAttemptAt = now + delay;
    return new ApiError(closeMessage(code), 0);
  }
}
