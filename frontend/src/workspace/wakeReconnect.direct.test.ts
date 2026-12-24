// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiClient } from '../api/http';
import { MahcodeSocket } from '../api/ws';
import { resetWake } from '../api/wake';
import { markThrottled, markTokenRejected, resetAuthStates } from '../store/authState';
import type { ServerConfig } from '../store/servers';
import { HostConnection } from './hostConnection';
import { advance, asPhone, FakeDirectSocket, mountSocket, setVisibility, suspendFor, timeUntil } from './wakeReconnect.testutil';

const server: ServerConfig = { id: 'wake-direct', name: 'd', baseUrl: 'http://127.0.0.1:4040', token: 'tok' };
let unmount: (() => void) | null = null;
let fetchMock: ReturnType<typeof vi.fn>;

async function connected() {
  const mounted = await mountSocket(server);
  unmount = mounted.unmount;
  await advance(200);
  const socket = mounted.socket();
  /** Open, on a socket whose path is alive. */
  const open = () => {
    const last = FakeDirectSocket.instances.at(-1)!;
    return socket.connectionState === 'open' && !last.cut && last.readyState === 1;
  };
  return { socket, open };
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(Math, 'random').mockReturnValue(0.5);
  asPhone();
  FakeDirectSocket.reset();
  vi.stubGlobal('WebSocket', FakeDirectSocket);
  fetchMock = vi.fn(() => Promise.resolve(new Response('{}')));
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  unmount?.();
  unmount = null;
  setVisibility('visible');
  resetWake();
  resetAuthStates();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const lose = () => {
  const socket = FakeDirectSocket.instances.at(-1)!;
  socket.readyState = 3;
  socket.onclose?.();
};

describe('direct: waking the app', () => {
  it('replaces a dead socket at once after a long suspend, without waiting for onclose', async () => {
    const { open } = await connected();
    FakeDirectSocket.cutAll();
    suspendFor(120_000);
    await advance(1);
    expect(await timeUntil(open)).toBeLessThanOrEqual(500);
  });

  it('keeps a healthy socket after a brief switch', async () => {
    const { open } = await connected();
    suspendFor(3_000);
    await advance(10_000);
    expect(open()).toBe(true);
    expect(FakeDirectSocket.instances).toHaveLength(1);
  });

  it('abandons a connect attempt started before the suspend', async () => {
    const { open } = await connected();
    FakeDirectSocket.down = true;
    lose();
    await advance(3_000);
    FakeDirectSocket.down = false;
    suspendFor(60_000);
    await advance(1);
    expect(await timeUntil(open)).toBeLessThanOrEqual(500);
  });

  it('abandons a hung auth probe', async () => {
    const { open } = await connected();
    fetchMock.mockImplementation(() => new Promise(() => {}));
    lose();
    await advance(10);
    suspendFor(60_000);
    await advance(1);
    expect(await timeUntil(open)).toBeLessThanOrEqual(500);
  });

  it('retries quickly when the network comes up 2 s after waking', async () => {
    const { open } = await connected();
    FakeDirectSocket.cutAll();
    FakeDirectSocket.down = true;
    fetchMock.mockImplementation(() => Promise.reject(new TypeError('offline')));
    suspendFor(300_000);
    await advance(2_000);
    FakeDirectSocket.down = false;
    expect(await timeUntil(open)).toBeLessThanOrEqual(3_000);
  });

  it('opens one socket for several wake events', async () => {
    await connected();
    FakeDirectSocket.cutAll();
    suspendFor(120_000);
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(Object.assign(new Event('pageshow'), { persisted: true }));
    await advance(5_000);
    expect(FakeDirectSocket.instances).toHaveLength(2);
  });

  it.each([
    ['a rejected token', () => markTokenRejected(server.id)],
    ['a throttle', () => markThrottled(server.id, Date.now() + 600_000)],
  ])('respects %s', async (_name, block) => {
    await connected();
    block();
    lose();
    const count = FakeDirectSocket.instances.length;
    suspendFor(120_000);
    await advance(30_000);
    expect(FakeDirectSocket.instances).toHaveLength(count);
  });
});

describe('background hosts', () => {
  it('reconnect on wake without any wiring of their own', async () => {
    const connection = new HostConnection(
      server,
      { createApi: (config) => new ApiClient(config), createSocket: (config) => new MahcodeSocket(config.baseUrl, config.token) },
      () => {},
    );
    connection.start();
    await advance(200);
    FakeDirectSocket.cutAll();
    suspendFor(120_000);
    await advance(200);
    expect(FakeDirectSocket.instances).toHaveLength(2);
    expect(FakeDirectSocket.instances[1]!.readyState).toBe(1);
    connection.stop();
  });
});
