import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Transport } from './transport';
import { MahcodeSocket } from './ws';
import { WATCH_DEBOUNCE_MS } from './workspaces';

class FakeSocket {
  static readonly OPEN = 1;
  static last: FakeSocket;
  readyState = 0;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  sent: { command: string; session_id?: string; session_ids?: string[] }[] = [];
  constructor() {
    FakeSocket.last = this;
  }
  send(data: string): void {
    this.sent.push(JSON.parse(data));
  }
  close(): void {
    this.readyState = 3;
  }
}

/** The sessions the daemon streams after applying `sent` in order. */
function streamed(sent: FakeSocket['sent']): string[] {
  return sent.reduce<string[]>((now, c) => {
    if (c.command === 'watch') return c.session_ids ?? [];
    if (c.command === 'subscribe') return c.session_id ? [c.session_id] : [];
    return now;
  }, []);
}

// The relay only swaps the transport under the same socket class.
const relayLike: Transport = {
  kind: 'relay',
  openSocket: () => new FakeSocket(),
  request: () => Promise.reject(new Error('unused')),
};

describe.each([
  ['direct', undefined],
  ['relay', relayLike],
])('MahcodeSocket watch and subscribe order (%s)', (_name, transport) => {
  let socket: MahcodeSocket;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('WebSocket', FakeSocket);
    socket = new MahcodeSocket('http://127.0.0.1:1', undefined, { probe: async () => undefined, transport });
    socket.connect();
    FakeSocket.last.readyState = FakeSocket.OPEN;
    FakeSocket.last.onopen?.();
  });

  afterEach(() => {
    socket.dispose();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  // A watched pane closes and an unwatched one opens in the same commit (tabbed
  // view to single pane): the debounced empty `watch` must not undo the latter.
  it('keeps the subscription of a pane opened while the last watch is released', () => {
    const unwatch = socket.watch('a');
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    unwatch();
    socket.subscribe('b');
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(streamed(FakeSocket.last.sent)).toEqual(['b']);
  });

  it('still stops watching when nothing else was subscribed since', () => {
    socket.subscribe('a');
    const unwatch = socket.watch('a');
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    unwatch();
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(streamed(FakeSocket.last.sent)).toEqual([]);
  });

  it('unsubscribes when the last pane closes after its subscribe and watch', () => {
    const unwatch = socket.watch('a');
    socket.subscribe('a');
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    unwatch();
    vi.advanceTimersByTime(WATCH_DEBOUNCE_MS);
    expect(FakeSocket.last.sent.at(-1)).toEqual({ command: 'watch', session_ids: [] });
  });
});
