import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { LIVENESS_PROBE_MS, MahcodeSocket, STALE_AFTER_MS } from './ws';

/** Browser WebSocket stand-in: tests open it and push frames by hand. */
class FakeSocket {
  static instances: FakeSocket[] = [];
  readyState = 0;
  sent: string[] = [];
  closed = false;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  constructor(readonly url: string) {
    FakeSocket.instances.push(this);
  }
  open(): void {
    this.readyState = 1;
    this.onopen?.();
  }
  receive(message: object): void {
    this.onmessage?.({ data: JSON.stringify(message) });
  }
  send(data: string): void {
    this.sent.push(data);
  }
  close(): void {
    this.readyState = 3;
    this.closed = true;
  }
}

const last = () => FakeSocket.instances[FakeSocket.instances.length - 1]!;
let socket: MahcodeSocket | null = null;

function openSocket(): MahcodeSocket {
  socket = new MahcodeSocket('http://127.0.0.1:4040', 'tok', { serverId: 'srv' });
  socket.subscribe('s1');
  socket.connect();
  last().open();
  return socket;
}

beforeEach(() => {
  vi.useFakeTimers();
  FakeSocket.instances = [];
  vi.stubGlobal('WebSocket', FakeSocket);
  vi.stubGlobal('fetch', vi.fn());
});

afterEach(() => {
  socket?.dispose();
  socket = null;
  vi.useRealTimers();
  vi.unstubAllGlobals();
  resetAuthStates();
});

describe('MahcodeSocket liveness', () => {
  it('keeps a socket that answers pings', async () => {
    openSocket();
    for (let i = 0; i < 6; i += 1) {
      await vi.advanceTimersByTimeAsync(25_000);
      last().receive({ kind: 'pong' });
    }
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it('reconnects and re-subscribes when nothing arrives for STALE_AFTER_MS', async () => {
    const s = openSocket();
    const states: string[] = [];
    s.onState((state) => states.push(state));
    const first = last();

    await vi.advanceTimersByTimeAsync(STALE_AFTER_MS + 25_000);

    expect(first.closed).toBe(true);
    expect(FakeSocket.instances).toHaveLength(2);
    last().open();
    expect(last().sent).toContain(JSON.stringify({ command: 'subscribe', session_id: 's1' }));
    expect(states).toContain('closed');
    expect(states[states.length - 1]).toBe('open');
  });

  it('checkLiveness reconnects a socket that does not answer its ping', async () => {
    const s = openSocket();
    s.checkLiveness();
    expect(last().sent).toContain(JSON.stringify({ command: 'ping' }));
    await vi.advanceTimersByTimeAsync(LIVENESS_PROBE_MS);
    expect(FakeSocket.instances).toHaveLength(2);
  });

  it('checkLiveness keeps a socket that answers', async () => {
    const s = openSocket();
    s.checkLiveness();
    await vi.advanceTimersByTimeAsync(100);
    last().receive({ kind: 'pong' });
    await vi.advanceTimersByTimeAsync(LIVENESS_PROBE_MS);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it('ignores frames from an abandoned socket', async () => {
    const s = openSocket();
    const stale = last();
    const seen: unknown[] = [];
    s.onMessage((m) => seen.push(m));
    s.checkLiveness();
    await vi.advanceTimersByTimeAsync(LIVENESS_PROBE_MS);
    stale.receive({ kind: 'pong' });
    expect(seen).toHaveLength(0);
  });
});
