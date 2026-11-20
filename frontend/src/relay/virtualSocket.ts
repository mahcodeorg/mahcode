// A WebSocket-like handle multiplexed over a `RelayChannel` (inner `ws_*`
// messages, design §5). It mimics the browser WebSocket closely enough for
// `MahcodeSocket`: readyState constants, `onopen`/`onmessage`/`onclose`, and an
// asynchronous `onclose` after a local `close()`.

import type { VirtualSocket } from '../api/transport';
import type { InnerMessage } from './framing';

const CONNECTING = 0;
const OPEN = 1;
const CLOSED = 3;

export class RelayVirtualSocket implements VirtualSocket {
  readyState = CONNECTING;
  onopen: ((event?: unknown) => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: ((event: { code: number; reason: string }) => void) | null = null;
  onerror: ((event?: unknown) => void) | null = null;
  private id: number | null = null;

  constructor(
    private readonly sendInner: (message: InnerMessage) => boolean,
    private readonly detach: (id: number) => void = () => {},
  ) {}

  /** Called by the channel when `ws_open` is sent under `id`. */
  attach(id: number): void {
    this.id = id;
  }

  send(data: string): void {
    if (this.readyState !== OPEN || this.id === null) throw new Error('socket is not open');
    if (!this.sendInner({ t: 'ws_message', id: this.id, text: data })) throw new Error('connection lost');
  }

  close(code = 1000, reason = ''): void {
    if (this.readyState === CLOSED) return;
    if (this.id !== null) {
      this.sendInner({ t: 'ws_close', id: this.id, code, reason });
      this.detach(this.id);
    }
    this.readyState = CLOSED;
    queueMicrotask(() => this.onclose?.({ code, reason }));
  }

  /** Daemon confirmed the upgrade (`ws_opened`). */
  opened(): void {
    if (this.readyState !== CONNECTING) return;
    this.readyState = OPEN;
    this.onopen?.();
  }

  message(data: string | Uint8Array): void {
    if (this.readyState === OPEN) this.onmessage?.({ data });
  }

  /** Remote close, channel loss, or a failed open. */
  closed(code: number, reason: string): void {
    if (this.readyState === CLOSED) return;
    this.readyState = CLOSED;
    this.onclose?.({ code, reason });
  }
}
