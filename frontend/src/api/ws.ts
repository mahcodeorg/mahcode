// Resilient WebSocket connection to the daemon's `/api/ws` endpoint.
//
// - Auth: with a token, subprotocols `['mahcode.v1', 'mahcode.bearer.<token>']`
//   (browsers cannot set an Authorization header on WebSocket upgrades).
// - Reconnects with capped exponential backoff + jitter.
// - Pings every 25s so proxies and mobile networks keep the socket alive.
// - Liveness: a socket that delivers nothing (not even a pong) for
//   `STALE_AFTER_MS` is half-dead (wedged proxy, suspended relay, dropped
//   mobile path): outgoing sends still succeed but no events arrive, so the UI
//   freezes mid-turn. It is torn down and reconnected, which re-subscribes and
//   re-fetches history. `checkLiveness()` runs the same check early on resume,
//   and `resume()` also tells listeners to catch up on anything missed.
// - A connect attempt that never opens (dead relay channel, network switch) is
//   abandoned after `CONNECT_TIMEOUT_MS`.
// - Re-sends the current subscription after every reconnect; listeners get an
//   `open` status so they can re-fetch history.
// - Auth: a rejected upgrade is invisible to JS (close code 1006), so after a
//   failed connection one rate-limited HTTP probe checks the token. `401`
//   stops reconnecting until the user edits the token; `429` pauses until
//   `Retry-After` expires (see `store/authState`). Network errors back off.

import type { ClientCommand, ServerMessage } from './types';
import { ApiClient } from './http';
import { authKey, getAuthState } from '../store/authState';
import { DirectTransport, SOCKET_OPEN, type Transport, type VirtualSocket } from './transport';
import { WatchSet } from './watchSet';

export type ConnectionState = 'connecting' | 'open' | 'closed';

type MessageListener = (message: ServerMessage) => void;
type StateListener = (state: ConnectionState, attempt: number) => void;

const PING_INTERVAL_MS = 25_000;
const MAX_BACKOFF_MS = 15_000;
/** No inbound frame for this long (two missed pongs + margin) means the socket is dead. */
export const STALE_AFTER_MS = 60_000;
/** After an explicit liveness ping (app resume), how long to wait for any reply. */
export const LIVENESS_PROBE_MS = 5_000;
/** A socket still not open after this long is abandoned and retried. */
export const CONNECT_TIMEOUT_MS = 20_000;
/** At most one auth probe per this interval, however fast reconnects fail. */
export const PROBE_MIN_INTERVAL_MS = 15_000;

export interface SocketOptions {
  /** Key into the auth state store; defaults to the base URL. */
  serverId?: string;
  /**
   * Authenticated HTTP request whose failure updates the auth state store.
   * Defaults to `GET /api/health` (same protection as `/api/ws`).
   */
  probe?: () => Promise<unknown>;
  /** Defaults to a direct WebSocket; relay servers pass their `RelayTransport`. */
  transport?: Transport;
  /** Reconnect backoff ceiling in ms (default 15 s); background hosts use a longer one. */
  maxBackoffMs?: number;
}

export class MahcodeSocket {
  private ws: VirtualSocket | null = null;
  private state: ConnectionState = 'closed';
  private attempt = 0;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private livenessTimer: ReturnType<typeof setTimeout> | null = null;
  private lastInboundAt = 0;
  private connectingSince = 0;
  private connectTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly resumeListeners = new Set<() => void>();
  /** Frames received on the current socket; a liveness probe watches it move. */
  private inboundCount = 0;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private disposed = false;
  private subscription: string | null | undefined = undefined;
  private readonly watchSet = new WatchSet((sessionIds) => {
    this.rawSend({ command: 'watch', session_ids: sessionIds });
  });
  private readonly messageListeners = new Set<MessageListener>();
  private readonly stateListeners = new Set<StateListener>();
  private probing = false;
  private lastProbeAt = -Infinity;
  private readonly transport: Transport;
  private readonly authKey: string;
  private readonly maxBackoffMs: number;
  private readonly probe: () => Promise<unknown>;

  constructor(baseUrl: string, token?: string, options: SocketOptions = {}) {
    // Direct: the token travels only in the `mahcode.bearer.` subprotocol (never
    // in the URL) and only over wss:// or to loopback. Relay: no bearer at all.
    this.transport = options.transport ?? new DirectTransport({ baseUrl, token });
    this.maxBackoffMs = options.maxBackoffMs ?? MAX_BACKOFF_MS;
    this.authKey = authKey({ id: options.serverId, baseUrl });
    this.probe =
      options.probe ?? (() => new ApiClient({ id: options.serverId, baseUrl, token }, this.transport).health());
  }

  get connectionState(): ConnectionState {
    return this.state;
  }

  connect(): void {
    if (this.disposed || this.ws || this.probing) return;
    if (this.authBlocked()) return;
    this.setState('connecting');
    let socket: VirtualSocket;
    try {
      socket = this.transport.openSocket('/api/ws', ['mahcode.v1']);
    } catch {
      this.onFailure();
      return;
    }
    this.ws = socket;
    this.connectingSince = Date.now();
    this.connectTimer = setTimeout(() => this.dropStale(), CONNECT_TIMEOUT_MS);
    socket.onopen = () => {
      if (this.ws !== socket) return;
      this.clearConnectTimer();
      this.attempt = 0;
      this.lastInboundAt = Date.now();
      this.setState('open');
      if (this.watchSet.hasActive) {
        this.rawSend({ command: 'watch', session_ids: this.watchSet.snapshot() });
      } else if (this.subscription !== undefined) {
        this.rawSend({ command: 'subscribe', session_id: this.subscription });
      }
      this.pingTimer = setInterval(() => {
        if (Date.now() - this.lastInboundAt >= STALE_AFTER_MS) {
          this.dropStale();
          return;
        }
        this.rawSend({ command: 'ping' });
      }, PING_INTERVAL_MS);
    };
    socket.onmessage = (event) => {
      if (this.ws === socket) {
        this.lastInboundAt = Date.now();
        this.inboundCount += 1;
      }
      if (typeof event.data !== 'string') return;
      let message: ServerMessage;
      try {
        message = JSON.parse(event.data) as ServerMessage;
      } catch {
        return;
      }
      for (const listener of this.messageListeners) listener(message);
    };
    socket.onclose = () => {
      if (this.ws !== socket) return;
      this.teardown();
      this.onFailure();
    };
    socket.onerror = () => {
      // `onclose` always follows; reconnect is handled there.
    };
  }

  /** Subscribe to a session (`null` = all sessions). Persisted across reconnects. */
  subscribe(sessionId: string | null): void {
    this.subscription = sessionId;
    // A plain `subscribe` replaces the daemon's set, cutting off other watched
    // panes until the next `watch`: send them along instead.
    if (sessionId !== null && this.watchSet.hasActive) {
      const others = this.watchSet.snapshot().filter((id) => id !== sessionId);
      this.rawSend({ command: 'watch', session_ids: [sessionId, ...others] });
      return;
    }
    this.rawSend({ command: 'subscribe', session_id: sessionId });
  }

  /** Listen for the app coming back (see `resume`). */
  onResume(listener: () => void): () => void {
    this.resumeListeners.add(listener);
    return () => this.resumeListeners.delete(listener);
  }

  /**
   * The app returned from the background or the network changed: check the
   * socket and let open views re-fetch what they may have missed.
   */
  resume(): void {
    if (this.disposed) return;
    this.checkLiveness();
    for (const listener of this.resumeListeners) listener();
  }

  /**
   * Add a ref-counted watch for `sessionId` (debounced into one `watch` command
   * and persisted across reconnects). Returns an idempotent unwatch disposer.
   */
  watch(sessionId: string): () => void {
    return this.watchSet.add(sessionId);
  }

  /** Send a command; returns false when the socket is not open. */
  send(command: ClientCommand): boolean {
    return this.rawSend(command);
  }

  /**
   * Force an immediate reconnect attempt (e.g. when the app regains focus).
   * Respects auth state: a rejected token or an active throttle is not retried.
   */
  reconnectNow(): void {
    if (this.disposed || this.probing || this.state === 'open' || this.state === 'connecting') return;
    if (getAuthState(this.authKey).kind !== 'ok') return;
    this.clearRetry();
    this.connect();
  }

  /**
   * Verify an open socket still delivers (e.g. when the app returns to the
   * foreground): ping, and reconnect if nothing arrives within
   * `LIVENESS_PROBE_MS`. A closed socket reconnects via `reconnectNow`.
   */
  checkLiveness(): void {
    if (this.disposed) return;
    if (this.state !== 'open') {
      // An attempt started before a suspend or network change may never finish.
      if (this.state === 'connecting' && Date.now() - this.connectingSince >= LIVENESS_PROBE_MS) this.dropStale();
      else this.reconnectNow();
      return;
    }
    if (this.livenessTimer) return;
    const countAtPing = this.inboundCount;
    const socket = this.ws;
    if (!this.rawSend({ command: 'ping' })) {
      this.dropStale();
      return;
    }
    this.livenessTimer = setTimeout(() => {
      this.livenessTimer = null;
      if (this.ws === socket && this.inboundCount === countAtPing) this.dropStale();
    }, LIVENESS_PROBE_MS);
  }

  onMessage(listener: MessageListener): () => void {
    this.messageListeners.add(listener);
    return () => this.messageListeners.delete(listener);
  }

  onState(listener: StateListener): () => void {
    this.stateListeners.add(listener);
    listener(this.state, this.attempt);
    return () => this.stateListeners.delete(listener);
  }

  dispose(): void {
    this.disposed = true;
    this.clearRetry();
    this.watchSet.dispose();
    const socket = this.ws;
    this.teardown();
    if (socket) {
      socket.onclose = null;
      socket.close();
    }
    this.messageListeners.clear();
    this.stateListeners.clear();
    this.resumeListeners.clear();
  }

  private rawSend(command: ClientCommand): boolean {
    if (!this.ws || this.ws.readyState !== SOCKET_OPEN) return false;
    try {
      this.ws.send(JSON.stringify(command));
      return true;
    } catch {
      return false;
    }
  }

  /** Abandon a socket that stopped delivering and reconnect right away. */
  private dropStale(): void {
    const socket = this.ws;
    if (!socket) return;
    // A silent relay socket usually means the shared channel under it is dead.
    this.transport.recycle?.(LIVENESS_PROBE_MS);
    if (this.ws !== socket) return;
    socket.onopen = null;
    socket.onclose = null;
    socket.onmessage = null;
    try {
      socket.close();
    } catch {
      /* already closing */
    }
    this.teardown();
    this.clearRetry();
    this.connect();
  }

  private clearConnectTimer(): void {
    if (this.connectTimer) clearTimeout(this.connectTimer);
    this.connectTimer = null;
  }

  private teardown(): void {
    this.clearConnectTimer();
    if (this.pingTimer) clearInterval(this.pingTimer);
    this.pingTimer = null;
    if (this.livenessTimer) clearTimeout(this.livenessTimer);
    this.livenessTimer = null;
    this.ws = null;
    this.setState('closed');
  }

  private clearRetry(): void {
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
  }

  /**
   * True when auth state forbids connecting. A rejected token stops the loop
   * for good (until a new socket is built with a new token); a throttle
   * schedules exactly one attempt for when it expires.
   */
  private authBlocked(): boolean {
    const state = getAuthState(this.authKey);
    if (state.kind === 'ok') return false;
    this.clearRetry();
    this.watchSet.dispose();
    if (this.state !== 'closed') this.setState('closed');
    if (state.kind === 'throttled') {
      this.retryTimer = setTimeout(() => {
        this.retryTimer = null;
        this.connect();
      }, Math.max(0, state.until - Date.now()) + 250);
    }
    return true;
  }

  /** A connection failed: probe auth (rate-limited), then back off or halt. */
  private onFailure(): void {
    if (this.disposed) return;
    if (this.state !== 'closed') this.setState('closed');
    if (this.authBlocked()) return;
    const now = Date.now();
    if (now - this.lastProbeAt < PROBE_MIN_INTERVAL_MS) {
      this.scheduleReconnect();
      return;
    }
    this.lastProbeAt = now;
    this.probing = true;
    void this.probe()
      .catch(() => {
        /* the probe records 401/429 in the auth store; anything else is a network error */
      })
      .finally(() => {
        this.probing = false;
        if (this.disposed || this.authBlocked()) return;
        this.scheduleReconnect();
      });
  }

  private scheduleReconnect(): void {
    if (this.disposed) return;
    this.attempt += 1;
    const base = Math.min(this.maxBackoffMs, 500 * 2 ** Math.min(this.attempt - 1, 8));
    const delay = base / 2 + Math.random() * (base / 2);
    this.setState('closed');
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      this.connect();
    }, delay);
  }

  private setState(state: ConnectionState): void {
    this.state = state;
    for (const listener of this.stateListeners) listener(state, this.attempt);
  }
}
