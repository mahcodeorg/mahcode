// Test double for the relay + daemon: a fake WebSocket factory whose sockets
// are answered by a TypeScript Noise responder (design §4.6: "TS also
// implements the responder role, used only by its own unit tests").
// Not imported by application code.

import { Reassembler, encodeMessage } from './framing';
import { NoiseResponder, prologueFor, type KeyPair, type Purpose, type TransportKeys } from './noise';
import type { WebSocketFactory, WebSocketLike } from './secureSocket';

const tick = () => Promise.resolve();

export class FakeWs implements WebSocketLike {
  binaryType = 'blob';
  readyState = 0;
  onopen: ((event: unknown) => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: ((event: { code: number; reason: string }) => void) | null = null;
  onerror: ((event: unknown) => void) | null = null;
  closedWith: { code?: number; reason?: string } | null = null;
  /** Dead network path: nothing gets through either way and nothing closes. */
  cut = false;

  constructor(
    readonly url: string,
    readonly protocols: string[],
    private readonly peer: DaemonPeer,
  ) {}

  send(data: Uint8Array | ArrayBuffer): void {
    if (this.cut) return;
    const bytes = data instanceof Uint8Array ? data.slice() : new Uint8Array(data);
    void tick().then(() => this.peer.receive(bytes));
  }

  close(code?: number, reason?: string): void {
    this.readyState = 3;
    this.closedWith = { code, reason };
  }

  /** Relay/daemon side: deliver bytes to the client. */
  deliver(bytes: Uint8Array): void {
    if (this.readyState !== 1 || this.cut) return;
    const copy = bytes.slice();
    this.onmessage?.({ data: copy.buffer });
  }

  /** Relay side: close the client WebSocket with `code`. */
  serverClose(code: number, reason = ''): void {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this.onclose?.({ code, reason });
  }

  open(): void {
    this.readyState = 1;
    this.onopen?.({});
  }
}

export type DaemonHandler = (message: Record<string, unknown>, peer: DaemonPeer) => void;

/** Daemon end of one client stream. */
export class DaemonPeer {
  ws!: FakeWs;
  keys: TransportKeys | null = null;
  initiatorStatic: Uint8Array | null = null;
  readonly received: Record<string, unknown>[] = [];
  private readonly responder: NoiseResponder;
  private readonly reassembler = new Reassembler();

  constructor(
    private readonly relay: FakeRelay,
    purpose: Purpose,
  ) {
    this.responder = new NoiseResponder({ staticKey: relay.daemonKey, prologue: prologueFor(relay.machineId, purpose) });
  }

  receive(bytes: Uint8Array): void {
    if (this.ws.readyState !== 1) return;
    if (!this.keys) {
      this.initiatorStatic = this.responder.readMessage1(bytes);
      if (this.relay.admit && !this.relay.admit(this.initiatorStatic)) {
        this.ws.serverClose(4403, 'unknown_device');
        return;
      }
      const { message, keys } = this.responder.writeMessage2();
      this.keys = keys;
      this.ws.deliver(message);
      this.relay.onHandshake?.(this);
      return;
    }
    const message = this.reassembler.push(this.keys.recv.decrypt(bytes));
    if (!message) return;
    this.received.push(message);
    this.relay.handler(message, this);
  }

  send(message: Record<string, unknown>): void {
    if (!this.keys) throw new Error('handshake not complete');
    for (const plaintext of encodeMessage(message)) this.ws.deliver(this.keys.send.encrypt(plaintext));
  }
}

export interface FakeRelayOptions {
  daemonKey: KeyPair;
  machineId: string;
  purpose?: Purpose;
  handler?: DaemonHandler;
  /** Daemon admission check on the initiator static key (connect). */
  admit?: (staticKey: Uint8Array) => boolean;
  /** Called after message 2 (e.g. to send `hello`). */
  onHandshake?: (peer: DaemonPeer) => void;
  /** Close code to apply right after the upgrade instead of serving. */
  rejectWith?: { code: number; reason?: string };
}

export class FakeRelay {
  readonly daemonKey: KeyPair;
  readonly machineId: string;
  readonly sockets: FakeWs[] = [];
  readonly peers: DaemonPeer[] = [];
  handler: DaemonHandler;
  admit?: (staticKey: Uint8Array) => boolean;
  onHandshake?: (peer: DaemonPeer) => void;
  rejectWith?: { code: number; reason?: string };
  /** While true, new connections hang: no open, no close (radio down). */
  down = false;
  private readonly purpose: Purpose;

  constructor(options: FakeRelayOptions) {
    this.daemonKey = options.daemonKey;
    this.machineId = options.machineId;
    this.purpose = options.purpose ?? 'connect';
    this.handler = options.handler ?? (() => {});
    this.admit = options.admit;
    this.rejectWith = options.rejectWith;
    this.onHandshake =
      options.onHandshake ??
      (this.purpose === 'connect'
        ? (peer) => peer.send({ t: 'hello', v: 1, device_id: 'dev1', machine_name: 'Home', daemon_version: '1.0.0' })
        : undefined);
  }

  get factory(): WebSocketFactory {
    return (url, protocols) => {
      const peer = new DaemonPeer(this, this.purpose);
      const ws = new FakeWs(url, protocols, peer);
      peer.ws = ws;
      this.sockets.push(ws);
      this.peers.push(peer);
      ws.cut = this.down;
      void tick().then(() => {
        if (ws.readyState !== 0 || ws.cut) return;
        ws.open();
        if (this.rejectWith) ws.serverClose(this.rejectWith.code, this.rejectWith.reason);
      });
      return ws;
    };
  }

  get last(): DaemonPeer {
    const peer = this.peers[this.peers.length - 1];
    if (!peer) throw new Error('no connection yet');
    return peer;
  }
}

/** Silently kill every connection made so far (a path lost during a suspend). */
export function cutAll(relay: FakeRelay): void {
  for (const ws of relay.sockets) ws.cut = true;
}

/** Flush the fake's promise-based delivery chain. */
export async function flush(rounds = 10): Promise<void> {
  for (let i = 0; i < rounds; i += 1) await tick();
}
