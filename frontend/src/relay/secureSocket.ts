// One relay WebSocket carrying a Noise IK session (initiator side).
//
// Opens the WSS, sends handshake message 1 on open, completes the handshake on
// the first binary message, then encrypts/decrypts inner-framed JSON messages.
// Any decrypt or framing failure closes the socket with 4400/4413 (design
// §4.2, §4.4). `onClose` fires exactly once, whoever closed.

import { FramingError, Reassembler, encodeMessage } from './framing';
import { NoiseError, NoiseInitiator, type KeyPair, type TransportKeys } from './noise';

/** The subset of the browser WebSocket the relay code needs (fakes implement it in tests). */
export interface WebSocketLike {
  binaryType: string;
  readonly readyState: number;
  send(data: Uint8Array | ArrayBuffer): void;
  close(code?: number, reason?: string): void;
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: unknown }) => void) | null;
  onclose: ((event: { code: number; reason: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
}

export type WebSocketFactory = (url: string, protocols: string[]) => WebSocketLike;

export const browserWebSocket: WebSocketFactory = (url, protocols) =>
  new WebSocket(url, protocols) as unknown as WebSocketLike;

export interface SecureSocketOptions {
  url: string;
  protocols: string[];
  prologue: Uint8Array;
  staticKey: KeyPair;
  remoteStatic: Uint8Array;
  factory?: WebSocketFactory;
  /** Fixed ephemeral (tests only). */
  ephemeral?: KeyPair;
}

export interface SecureSocketEvents {
  onHandshake?(keys: TransportKeys): void;
  /** Any decrypted transport message, also one chunk of a larger message. */
  onChunk?(): void;
  onMessage(message: Record<string, unknown>): void;
  onClose(code: number, reason: string): void;
}

function asBytes(data: unknown): Uint8Array | null {
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  return null;
}

export class SecureSocket {
  private readonly ws: WebSocketLike;
  private readonly initiator: NoiseInitiator;
  private keys: TransportKeys | null = null;
  private readonly reassembler = new Reassembler();
  private closed = false;

  constructor(
    options: SecureSocketOptions,
    private readonly events: SecureSocketEvents,
  ) {
    this.initiator = new NoiseInitiator({
      staticKey: options.staticKey,
      remoteStatic: options.remoteStatic,
      prologue: options.prologue,
      ephemeral: options.ephemeral,
    });
    this.ws = (options.factory ?? browserWebSocket)(options.url, options.protocols);
    this.ws.binaryType = 'arraybuffer';
    this.ws.onopen = () => {
      if (this.closed) return;
      try {
        this.ws.send(this.initiator.writeMessage1());
      } catch {
        this.fail(4400, 'handshake_failed');
      }
    };
    this.ws.onmessage = (event) => this.receive(event.data);
    this.ws.onclose = (event) => this.finish(event.code, event.reason);
    this.ws.onerror = () => {
      /* `onclose` follows */
    };
  }

  get established(): boolean {
    return this.keys !== null && !this.closed;
  }

  /** Encrypts and sends one inner message; false when the session is not established. */
  send(message: object): boolean {
    if (!this.keys || this.closed) return false;
    try {
      for (const plaintext of encodeMessage(message as Record<string, unknown>)) {
        this.ws.send(this.keys.send.encrypt(plaintext));
      }
      return true;
    } catch {
      this.fail(4400, 'send_failed');
      return false;
    }
  }

  close(code = 1000, reason = ''): void {
    if (this.closed) return;
    try {
      this.ws.close(code, reason);
    } catch {
      /* already closing */
    }
    this.finish(code, reason);
  }

  private receive(data: unknown): void {
    if (this.closed) return;
    const bytes = asBytes(data);
    if (!bytes) {
      this.fail(4400, 'text_frame');
      return;
    }
    try {
      if (!this.keys) {
        this.keys = this.initiator.readMessage2(bytes);
        this.events.onHandshake?.(this.keys);
        return;
      }
      const plaintext = this.keys.recv.decrypt(bytes);
      this.events.onChunk?.();
      const message = this.reassembler.push(plaintext);
      if (message) this.events.onMessage(message);
    } catch (error) {
      if (error instanceof FramingError) this.fail(error.code, error.message);
      else if (error instanceof NoiseError) this.fail(4400, error.message);
      else throw error;
    }
  }

  private fail(code: number, reason: string): void {
    this.close(code, reason);
  }

  private finish(code: number, reason: string): void {
    if (this.closed) return;
    this.closed = true;
    this.ws.onopen = null;
    this.ws.onmessage = null;
    this.ws.onclose = null;
    this.events.onClose(code, reason ?? '');
  }
}

/** `https://relay` → `wss://relay<path>` (http → ws, for local tests). */
export function relaySocketUrl(relayUrl: string, path: string): string {
  const url = new URL(relayUrl);
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
  url.pathname = `${url.pathname.replace(/\/+$/, '')}${path}`;
  url.search = '';
  url.hash = '';
  return url.toString();
}
