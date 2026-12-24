// Transport abstraction (relay design §8.2): `ApiClient` and `MahcodeSocket`
// talk to a daemon either directly (fetch / WebSocket, bearer token) or
// through an end-to-end encrypted relay channel (`RelayTransport`).

import { TOKEN_TRANSPORT_MESSAGE, canSendToken } from '../store/tokenPolicy';
import { ApiError } from './errors';

export interface TransportResponse {
  status: number;
  headers: { get(name: string): string | null };
  text(): Promise<string>;
  /** Raw body bytes (binary downloads such as image attachments). */
  arrayBuffer(): Promise<ArrayBuffer>;
  /** Optional readable stream for chunked NDJSON responses (direct fetch). */
  body?: ReadableStream<Uint8Array> | null;
}

export interface RequestInit {
  headers: Record<string, string>;
  body?: string;
  signal?: AbortSignal;
}

/** WebSocket-like handle; `readyState` uses the browser constants (1 = open). */
export interface VirtualSocket {
  readonly readyState: number;
  send(data: string): void;
  close(code?: number, reason?: string): void;
  onopen: ((event?: unknown) => void) | null;
  onmessage: ((event: { data: unknown }) => void) | null;
  onclose: ((event: { code: number; reason: string }) => void) | null;
  onerror: ((event?: unknown) => void) | null;
}

export const SOCKET_OPEN = 1;

export interface Transport {
  readonly kind: 'direct' | 'relay';
  /** Message for a rejected credential (relay: "pair again"). */
  readonly rejectedMessage?: string;
  /** Rejects on network failure; resolves with any HTTP status. */
  request(method: string, path: string, init: RequestInit): Promise<TransportResponse>;
  openSocket(path: string, protocols: string[]): VirtualSocket;
  /** Drop a shared connection that delivered nothing for `silentMs` (relay only). */
  recycle?(silentMs: number): void;
  /**
   * The app woke: drop the shared connection's backoff and unfinished attempt,
   * and with `replace` an established connection too (relay only).
   */
  wake?(replace: boolean): void;
}

/** `ws(s)://host<path>` derived from the HTTP base URL. */
export function wsUrlFor(baseUrl: string, path = '/api/ws'): string {
  const url = new URL(baseUrl);
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
  url.pathname = `${url.pathname.replace(/\/+$/, '')}${path}`;
  url.search = '';
  url.hash = '';
  return url.toString();
}

/** Plain fetch / WebSocket to the daemon, with today's bearer token handling. */
export class DirectTransport implements Transport {
  readonly kind = 'direct' as const;

  constructor(private readonly server: { baseUrl: string; token?: string }) {}

  async request(method: string, path: string, init: RequestInit): Promise<TransportResponse> {
    const headers = { ...init.headers };
    if (this.server.token) {
      // Defense in depth: never send the token over cleartext to a remote host.
      if (!canSendToken(this.server.baseUrl)) throw new ApiError(TOKEN_TRANSPORT_MESSAGE, 0);
      headers.Authorization = `Bearer ${this.server.token}`;
    }
    return fetch(`${this.server.baseUrl}${path}`, { method, headers, body: init.body, signal: init.signal });
  }

  /**
   * The token travels only in the `mahcode.bearer.` subprotocol (never in the
   * URL) and only over wss:// or to loopback. Without a token no subprotocol
   * is offered.
   */
  openSocket(path: string, protocols: string[]): VirtualSocket {
    const url = wsUrlFor(this.server.baseUrl, path);
    const token = this.server.token && canSendToken(url) ? this.server.token : undefined;
    const socket = token ? new WebSocket(url, [...protocols, `mahcode.bearer.${token}`]) : new WebSocket(url);
    return socket as unknown as VirtualSocket;
  }
}
