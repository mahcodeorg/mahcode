import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { clearTokenRejected, getAuthState, resetAuthStates } from '../store/authState';
import { MahcodeSocket, PROBE_MIN_INTERVAL_MS } from './ws';

const NOW = Date.UTC(2026, 10, 12, 12, 0, 0);
const BASE = 'http://127.0.0.1:4040';

/** Minimal stand-in for the browser WebSocket: tests drive open/close by hand. */
class FakeSocket {
  static readonly OPEN = 1;
  static instances: FakeSocket[] = [];
  readyState = 0;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  sent: string[] = [];
  constructor(
    readonly url: string,
    readonly protocols?: string[],
  ) {
    FakeSocket.instances.push(this);
  }
  send(data: string): void {
    this.sent.push(data);
  }
  open(): void {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.();
  }
  close(): void {
    this.readyState = 3;
  }
  /** Simulate a rejected/failed upgrade (browser reports close 1006). */
  fail(): void {
    this.readyState = 3;
    this.onclose?.();
  }
}

function json(status: number, headers: Record<string, string> = {}): Response {
  return new Response('{}', { status, headers: { 'Content-Type': 'application/json', ...headers } });
}

let fetchMock: ReturnType<typeof vi.fn>;
let socket: MahcodeSocket | null = null;

function connect(): MahcodeSocket {
  socket = new MahcodeSocket(BASE, 'tok', { serverId: 'srv' });
  socket.connect();
  return socket;
}

const last = () => FakeSocket.instances[FakeSocket.instances.length - 1]!;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  FakeSocket.instances = [];
  vi.stubGlobal('WebSocket', FakeSocket);
  fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  socket?.dispose();
  socket = null;
  vi.useRealTimers();
  vi.unstubAllGlobals();
  resetAuthStates();
});

describe('MahcodeSocket auth handling', () => {
  it('authenticates via the bearer subprotocol', () => {
    connect();
    expect(last().protocols).toEqual(['mahcode.v1', 'mahcode.bearer.tok']);
  });

  it('stops reconnecting when the probe gets 401', async () => {
    fetchMock.mockResolvedValue(json(401));
    const s = connect();
    last().fail();
    await vi.advanceTimersByTimeAsync(0);

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(getAuthState('srv').kind).toBe('token_rejected');
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(FakeSocket.instances).toHaveLength(1);

    s.reconnectNow();
    expect(FakeSocket.instances).toHaveLength(1);
    expect(s.connectionState).toBe('closed');
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('reconnects again once the rejected state is cleared (token updated)', async () => {
    fetchMock.mockResolvedValue(json(401));
    const s = connect();
    last().fail();
    await vi.advanceTimersByTimeAsync(0);

    clearTokenRejected('srv');
    s.reconnectNow();
    expect(FakeSocket.instances).toHaveLength(2);
  });

  it('pauses until Retry-After expires when the probe gets 429', async () => {
    fetchMock.mockResolvedValue(json(429, { 'Retry-After': '30' }));
    const s = connect();
    last().fail();
    await vi.advanceTimersByTimeAsync(0);
    expect(getAuthState('srv')).toEqual({ kind: 'throttled', until: NOW + 30_000 });

    s.reconnectNow();
    await vi.advanceTimersByTimeAsync(29_000);
    expect(FakeSocket.instances).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(2_000);
    expect(FakeSocket.instances).toHaveLength(2);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('keeps the normal backoff on network errors and rate-limits probes', async () => {
    fetchMock.mockRejectedValue(new TypeError('Failed to fetch'));
    connect();
    last().fail();
    await vi.advanceTimersByTimeAsync(0);
    expect(getAuthState('srv').kind).toBe('ok');

    // First backoff is at most 500 ms.
    await vi.advanceTimersByTimeAsync(500);
    expect(FakeSocket.instances).toHaveLength(2);

    // A second quick failure reconnects without probing again.
    last().fail();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(FakeSocket.instances).toHaveLength(3);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // Once the probe interval has passed, the next failure probes again.
    await vi.advanceTimersByTimeAsync(PROBE_MIN_INTERVAL_MS);
    last().fail();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it('keeps reconnecting when the probe succeeds (transient drop)', async () => {
    fetchMock.mockResolvedValue(new Response(JSON.stringify({ version: '1' }), { status: 200 }));
    connect();
    last().fail();
    await vi.advanceTimersByTimeAsync(500);
    expect(FakeSocket.instances).toHaveLength(2);
  });

  it('does not open a socket at all while the server is throttled', async () => {
    fetchMock.mockResolvedValue(json(429, { 'Retry-After': '60' }));
    const first = connect();
    last().fail();
    await vi.advanceTimersByTimeAsync(0);
    first.dispose();

    const second = connect();
    expect(FakeSocket.instances).toHaveLength(1);
    expect(second.connectionState).toBe('closed');
    await vi.advanceTimersByTimeAsync(61_000);
    expect(FakeSocket.instances).toHaveLength(2);
  });

  it('preserves watchSet subscriptions across 429 throttle and restores them on reconnect', async () => {
    fetchMock.mockResolvedValue(json(429, { 'Retry-After': '10' }));
    const s = connect();
    const first = last();
    first.open();
    s.watch('s1');
    first.fail();
    await vi.advanceTimersByTimeAsync(0);
    expect(getAuthState('srv').kind).toBe('throttled');

    await vi.advanceTimersByTimeAsync(11_000);
    expect(FakeSocket.instances).toHaveLength(2);
    const second = last();
    second.open();
    const watches = second.sent
      .map((raw) => JSON.parse(raw) as { command?: string; session_ids?: string[] })
      .filter((msg) => msg.command === 'watch');
    expect(watches.some((msg) => msg.session_ids?.includes('s1'))).toBe(true);
  });

  it('disposes watchSet subscriptions on 401 token_rejected', async () => {
    fetchMock.mockResolvedValue(json(401));
    const s = connect();
    const first = last();
    first.open();
    s.watch('s1');
    first.fail();
    await vi.advanceTimersByTimeAsync(0);
    expect(getAuthState('srv').kind).toBe('token_rejected');

    clearTokenRejected('srv');
    s.reconnectNow();
    expect(FakeSocket.instances).toHaveLength(2);
    const second = last();
    second.open();
    const watches = second.sent
      .map((raw) => JSON.parse(raw) as { command?: string; session_ids?: string[] })
      .filter((msg) => msg.command === 'watch');
    expect(watches).toHaveLength(0);
  });
});
