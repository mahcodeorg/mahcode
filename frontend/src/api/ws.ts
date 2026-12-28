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
// - Wake (app foreground, network back; see `wake.ts`): backoff is forgotten,
//   attempts and probes started before are abandoned, a socket that is likely
//   dead is replaced at once (otherwise a short ping decides), and for
//   `WAKE_WINDOW_MS` attempts are short and retried quickly. A rejected token
//   or a throttle still blocks.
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
import { onWake, quickRetryDelay, WAKE_WINDOW_MS, type Wake } from './wake';
import { WatchSet } from './watchSet';

export type ConnectionState = 'connecting' | 'open' | 'closed';

type MessageListener = (message: ServerMessage) => void;
type StateListener = (state: ConnectionState, attempt: number) => void;

const PING_INTERVAL_MS = 25_000;
const MAX_BACKOFF_MS = 15_000;
/** No inbound frame for this long (two missed pongs + margin) means the socket is dead. */
export const STALE_AFTER_MS = 60_000;
/** After an explicit liveness ping (app resume), how long to wait for any reply. */
export const LIVENESS_PROBE_MS = 2_000;
/** A socket still not open after this long is abandoned and retried. */
export const CONNECT_TIMEOUT_MS = 20_000;
/** Shorter limits for the first attempts after a wake; slow networks get the full one next. */
export const WAKE_CONNECT_TIMEOUTS_MS = [4_000, 9_000];
/** An attempt younger than this was started by this wake: keep it. */
const FRESH_ATTEMPT_MS = 500;
/** Longest a reconnect waits for the auth probe, after a wake and otherwise. */
const WAKE_PROBE_GATE_MS = 2_000;
const PROBE_GATE_MS = 5_000;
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
  private livenessStartedAt = 0;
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
  /** Bumped to disown a probe in flight. */
  private probeGeneration = 0;
  private probeGate: ReturnType<typeof setTimeout> | null = null;
  /** End of the quick-retry window that follows a wake. */
  private quickUntil = 0;
  private quickAttempts = 0;
  private quickRetries = 0;
  private readonly offWake: () => void;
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
    this.offWake = onWake((wake) => this.resume(wake));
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
    const timeout =
      (Date.now() < this.quickUntil ? WAKE_CONNECT_TIMEOUTS_MS[this.quickAttempts++] : undefined) ?? CONNECT_TIMEOUT_MS;
    this.connectTimer = setTimeout(() => this.dropStale(), timeout);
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
    // The last watch may just have been released: its empty set must not undo this.
    if (!this.watchSet.hasActive) this.watchSet.cancelPending();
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
  resume(wake: Wake = { replace: false }): void {
    if (this.disposed) return;
    // Reconnect first, so listeners re-fetch over the new connection.
    this.wake(wake);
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
   * Force an immediate reconnect attempt (e.g. the user taps "Retry now").
   * Respects auth state: a rejected token or an active throttle is not retried.
   */
  reconnectNow(): void {
    if (this.state !== 'open') this.wake({ replace: false });
  }

  /**
   * Verify an open socket still delivers: ping, and reconnect if nothing
   * arrives within `LIVENESS_PROBE_MS`. A closed socket reconnects at once.
   */
  checkLiveness(): void {
    this.wake({ replace: false });
  }

  private wake({ replace }: Wake): void {
    if (this.disposed || getAuthState(this.authKey).kind !== 'ok') return;
    const now = Date.now();
    this.quickUntil = now + WAKE_WINDOW_MS;
    this.quickRetries = 0;
    this.quickAttempts = 0;
    if (this.state === 'open') {
      const dead = replace || now - this.lastInboundAt >= STALE_AFTER_MS;
      // A socket opened moments ago is not replaced, only checked.
      if (!dead || now - this.connectingSince < WAKE_WINDOW_MS) {
        this.transport.wake?.(false);
        this.probeLiveness();
        return;
      }
    } else if (this.state === 'connecting' && now - this.connectingSince < FRESH_ATTEMPT_MS) {
      this.transport.wake?.(replace);
      return;
    }
    const attempting = this.state === 'connecting';
    this.discardSocket();
    this.clearRetry();
    this.cancelProbe();
    this.lastProbeAt = -Infinity;
    this.attempt = 0;
    this.transport.wake?.(replace);
    // An unanswered virtual socket may mean the shared channel is dead.
    if (attempting) this.transport.recycle?.(LIVENESS_PROBE_MS);
    this.connect();
  }

  private probeLiveness(): void {
    // Keep a running probe; restart only one left over from before a suspend.
    if (this.livenessTimer && Date.now() - this.livenessStartedAt < LIVENESS_PROBE_MS) return;
    if (this.livenessTimer) clearTimeout(this.livenessTimer);
    this.livenessTimer = null;
    const countAtPing = this.inboundCount;
    const socket = this.ws;
    if (!this.rawSend({ command: 'ping' })) {
      this.dropStale();
      return;
    }
    this.livenessStartedAt = Date.now();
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
    this.offWake();
    this.clearRetry();
    this.cancelProbe();
    this.watchSet.dispose();
    this.discardSocket();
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

  /** Let go of the current socket without waiting for its `onclose`. */
  private discardSocket(): void {
    const socket = this.ws;
    if (socket) {
      socket.onopen = null;
      socket.onclose = null;
      socket.onmessage = null;
      try {
        socket.close();
      } catch {
        /* already closing */
      }
    }
    this.teardown();
  }

  /** Abandon a socket that stopped delivering and reconnect right away. */
  private dropStale(): void {
    if (!this.ws) return;
    this.discardSocket();
    // A silent relay socket usually means the shared channel under it is dead.
    this.transport.recycle?.(LIVENESS_PROBE_MS);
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
    if (state.kind === 'token_rejected') this.watchSet.dispose();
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
    const generation = ++this.probeGeneration;
    // A probe over a dead path must not hold back the next attempt for long.
    this.probeGate = setTimeout(
      () => {
        this.probeGate = null;
        this.probing = false;
        this.scheduleReconnect();
      },
      now < this.quickUntil ? WAKE_PROBE_GATE_MS : PROBE_GATE_MS,
    );
    void this.probe()
      .catch(() => {
        /* the probe records 401/429 in the auth store; anything else is a network error */
      })
      .finally(() => {
        if (this.disposed || generation !== this.probeGeneration) return;
        const gated = this.probeGate !== null;
        this.cancelProbe();
        // A verdict after the gate still counts: it stops the scheduled retry.
        if (!gated) {
          if (!this.ws) this.authBlocked();
          return;
        }
        if (this.authBlocked()) return;
        this.scheduleReconnect();
      });
  }

  private cancelProbe(): void {
    if (this.probeGate) clearTimeout(this.probeGate);
    this.probeGate = null;
    this.probing = false;
  }

  private scheduleReconnect(): void {
    if (this.disposed) return;
    let delay: number;
    if (Date.now() < this.quickUntil) {
      delay = quickRetryDelay(this.quickRetries++);
    } else {
      this.attempt += 1;
      const base = Math.min(this.maxBackoffMs, 500 * 2 ** Math.min(this.attempt - 1, 8));
      delay = base / 2 + Math.random() * (base / 2);
    }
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
