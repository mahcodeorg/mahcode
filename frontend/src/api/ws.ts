// Resilient WebSocket connection to the daemon's `/api/ws` endpoint.
//
// - Auth: with a token, subprotocols `['mahcode.v1', 'mahcode.bearer.<token>']`
//   (browsers cannot set an Authorization header on WebSocket upgrades).
// - Reconnects with capped exponential backoff + jitter.
// - Pings every 25s so proxies and mobile networks keep the socket alive.
// - Re-sends the current subscription after every reconnect; listeners get an
//   `open` status so they can re-fetch history.

import type { ClientCommand, ServerMessage } from './types';
import { wsUrlFor } from './http';
import { canSendToken } from '../store/tokenPolicy';

export type ConnectionState = 'connecting' | 'open' | 'closed';

type MessageListener = (message: ServerMessage) => void;
type StateListener = (state: ConnectionState, attempt: number) => void;

const PING_INTERVAL_MS = 25_000;
const MAX_BACKOFF_MS = 15_000;

export class MahcodeSocket {
  private ws: WebSocket | null = null;
  private state: ConnectionState = 'closed';
  private attempt = 0;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private disposed = false;
  private subscription: string | null | undefined = undefined;
  private readonly messageListeners = new Set<MessageListener>();
  private readonly stateListeners = new Set<StateListener>();
  private readonly url: string;
  private readonly token: string | undefined;

  constructor(
    baseUrl: string,
    token?: string,
  ) {
    this.url = wsUrlFor(baseUrl);
    // The token travels only in the `mahcode.bearer.` subprotocol (never in the
    // URL) and only over wss:// or to loopback.
    this.token = token && canSendToken(this.url) ? token : undefined;
  }

  get connectionState(): ConnectionState {
    return this.state;
  }

  connect(): void {
    if (this.disposed || this.ws) return;
    this.setState('connecting');
    let socket: WebSocket;
    try {
      socket = this.token
        ? new WebSocket(this.url, ['mahcode.v1', `mahcode.bearer.${this.token}`])
        : new WebSocket(this.url);
    } catch {
      this.scheduleReconnect();
      return;
    }
    this.ws = socket;
    socket.onopen = () => {
      if (this.ws !== socket) return;
      this.attempt = 0;
      this.setState('open');
      if (this.subscription !== undefined) {
        this.rawSend({ command: 'subscribe', session_id: this.subscription });
      }
      this.pingTimer = setInterval(() => this.rawSend({ command: 'ping' }), PING_INTERVAL_MS);
    };
    socket.onmessage = (event: MessageEvent) => {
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
      this.scheduleReconnect();
    };
    socket.onerror = () => {
      // `onclose` always follows; reconnect is handled there.
    };
  }

  /** Subscribe to a session (`null` = all sessions). Persisted across reconnects. */
  subscribe(sessionId: string | null): void {
    this.subscription = sessionId;
    this.rawSend({ command: 'subscribe', session_id: sessionId });
  }

  /** Send a command; returns false when the socket is not open. */
  send(command: ClientCommand): boolean {
    return this.rawSend(command);
  }

  /** Force an immediate reconnect attempt (e.g. when the app regains focus). */
  reconnectNow(): void {
    if (this.disposed || this.state === 'open' || this.state === 'connecting') return;
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
    this.connect();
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
    if (this.retryTimer) clearTimeout(this.retryTimer);
    const socket = this.ws;
    this.teardown();
    if (socket) {
      socket.onclose = null;
      socket.close();
    }
    this.messageListeners.clear();
    this.stateListeners.clear();
  }

  private rawSend(command: ClientCommand): boolean {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return false;
    try {
      this.ws.send(JSON.stringify(command));
      return true;
    } catch {
      return false;
    }
  }

  private teardown(): void {
    if (this.pingTimer) clearInterval(this.pingTimer);
    this.pingTimer = null;
    this.ws = null;
    this.setState('closed');
  }

  private scheduleReconnect(): void {
    if (this.disposed) return;
    this.attempt += 1;
    const base = Math.min(MAX_BACKOFF_MS, 500 * 2 ** Math.min(this.attempt - 1, 5));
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
