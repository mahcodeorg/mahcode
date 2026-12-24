import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAuthStates } from '../store/authState';
import type { Transport, VirtualSocket } from './transport';
import { CONNECT_TIMEOUT_MS, LIVENESS_PROBE_MS, MahcodeSocket } from './ws';

class FakeSocket implements VirtualSocket {
  readyState = 0;
  sent: string[] = [];
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  open(): void {
    this.readyState = 1;
    this.onopen?.();
  }
  send(data: string): void {
    this.sent.push(data);
  }
  close(): void {
    this.readyState = 3;
  }
}

const sockets: FakeSocket[] = [];
const recycle = vi.fn();
const transport: Transport = {
  kind: 'relay',
  request: () => Promise.reject(new Error('unused')),
  openSocket: () => {
    sockets.push(new FakeSocket());
    return sockets.at(-1)!;
  },
  recycle,
};
let socket: MahcodeSocket;

beforeEach(() => {
  vi.useFakeTimers();
  sockets.length = 0;
  recycle.mockClear();
  socket = new MahcodeSocket('http://127.0.0.1:4040', undefined, { transport, probe: () => Promise.resolve() });
  socket.connect();
});

afterEach(() => {
  socket.dispose();
  vi.useRealTimers();
  resetAuthStates();
});

describe('MahcodeSocket resume', () => {
  it('abandons a connect attempt that never opens', async () => {
    await vi.advanceTimersByTimeAsync(CONNECT_TIMEOUT_MS);
    expect(recycle).toHaveBeenCalled();
    expect(sockets).toHaveLength(2);
  });

  it('restarts an old connect attempt on resume', async () => {
    await vi.advanceTimersByTimeAsync(LIVENESS_PROBE_MS);
    socket.resume();
    expect(sockets).toHaveLength(2);
  });

  it('recycles the transport when an open socket goes silent after resume', async () => {
    sockets[0]!.open();
    const listener = vi.fn();
    socket.onResume(listener);
    socket.resume();
    expect(listener).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(LIVENESS_PROBE_MS);
    expect(recycle).toHaveBeenCalledWith(LIVENESS_PROBE_MS);
    expect(sockets).toHaveLength(2);
  });

  it('keeps other watched panes when one pane subscribes', async () => {
    sockets[0]!.open();
    socket.watch('a');
    await vi.advanceTimersByTimeAsync(500);
    socket.subscribe('b');
    expect(sockets[0]!.sent.at(-1)).toBe(JSON.stringify({ command: 'watch', session_ids: ['b', 'a'] }));
  });
});

describe('MahcodeSocket repeated resume', () => {
  it('does not let a later event push the running probe back', async () => {
    sockets[0]!.open();
    socket.resume();
    await vi.advanceTimersByTimeAsync(LIVENESS_PROBE_MS - 100);
    socket.resume();
    await vi.advanceTimersByTimeAsync(100);
    expect(sockets).toHaveLength(2);
  });
});
