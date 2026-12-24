// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { releaseTransport, setRelaySocketFactory, transportFor } from '../api/transportFor';
import { toBase64Url } from '../relay/b64';
import { cutAll, FakeRelay } from '../relay/fakeRelay.testutil';
import { keyPairFromPrivate } from '../relay/noise';
import { getAuthState, markThrottled, markTokenRejected, resetAuthStates } from '../store/authState';
import { upsertRelayServer } from '../store/servers';
import { resetWake } from '../api/wake';
import { advance, asPhone, mountSocket, setVisibility, suspendFor, timeUntil } from './wakeReconnect.testutil';

const daemonKey = keyPairFromPrivate(new Uint8Array(32).fill(3));
const machineId = 'ab'.repeat(16);
const { server } = upsertRelayServer(
  [],
  {
    name: 'Home',
    relay: { relayUrl: 'https://relay.example', machineId, daemonKey: toBase64Url(daemonKey.publicKey), deviceId: 'd' },
    secrets: { clientToken: 't', devicePrivateKey: toBase64Url(new Uint8Array(32).fill(1)) },
  },
  'wake-relay',
);

let relay: FakeRelay;
let healthStatus = 200;
let unmount: (() => void) | null = null;

async function connected() {
  const mounted = await mountSocket(server);
  unmount = mounted.unmount;
  await timeUntil(() => mounted.socket().connectionState === 'open', 5_000);
  const socket = mounted.socket();
  /** Open on a relay connection newer than the first one. */
  const fresh = () => socket.connectionState === 'open' && relay.sockets.filter((ws) => !ws.cut && ws.readyState === 1).length > 0;
  return { socket, open: () => socket.connectionState === 'open', fresh };
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(Math, 'random').mockReturnValue(0.5);
  asPhone();
  healthStatus = 200;
  relay = new FakeRelay({
    daemonKey,
    machineId,
    handler: (message, peer) => {
      if (message.t === 'ping') peer.send({ t: 'pong', nonce: message.nonce as string });
      if (message.t === 'ws_open') peer.send({ t: 'ws_opened', id: message.id as number });
      if (message.t === 'ws_message' && String(message.text).includes('"ping"')) {
        peer.send({ t: 'ws_message', id: message.id as number, text: '{"kind":"pong"}' });
      }
      if (message.t === 'http_request') {
        peer.send({ t: 'http_response', id: message.id as number, status: healthStatus, headers: [], body: '{}' });
      }
    },
  });
  setRelaySocketFactory(relay.factory);
});

afterEach(() => {
  unmount?.();
  unmount = null;
  releaseTransport(server.id);
  setRelaySocketFactory(undefined);
  setVisibility('visible');
  resetWake();
  resetAuthStates();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('relay: waking the app', () => {
  it('replaces a dead socket at once after a long suspend', async () => {
    const { fresh } = await connected();
    cutAll(relay);
    suspendFor(120_000);
    await advance(1);
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(1_000);
  });

  it('keeps a healthy socket across a brief app switch, without a flicker', async () => {
    const { socket } = await connected();
    const states: string[] = [];
    socket.onState((state) => states.push(state));
    suspendFor(3_000);
    await advance(10_000);
    expect(states).toEqual(['open']);
    expect(relay.sockets).toHaveLength(1);
  });

  it('recovers a socket that died during a brief switch after a short probe', async () => {
    const { fresh } = await connected();
    cutAll(relay);
    suspendFor(3_000);
    await advance(1);
    // Probe (2 s), then an immediate reconnect.
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(2_500);
  });

  it('skips the channel backoff (machine was offline)', async () => {
    const { fresh } = await connected();
    relay.rejectWith = { code: 4503 };
    relay.sockets[0]!.serverClose(4503);
    await advance(120_000);
    relay.rejectWith = undefined;
    suspendFor(60_000);
    await advance(1);
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(1_000);
  });

  it('abandons a handshake frozen by the suspend', async () => {
    const { open, fresh } = await connected();
    relay.down = true;
    relay.sockets[0]!.serverClose(1006);
    await advance(3_000);
    expect(open()).toBe(false);
    relay.down = false;
    suspendFor(60_000);
    await advance(1);
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(1_000);
  });

  it('abandons an auth probe frozen by the suspend', async () => {
    const { fresh } = await connected();
    // The probe goes out on a channel that then dies under it.
    const handler = relay.handler;
    relay.handler = (message, peer) => (message.t === 'http_request' || message.t === 'ws_open' ? undefined : handler(message, peer));
    relay.last.send({ t: 'ws_close', id: 1, code: 1011 });
    await advance(2_000);
    cutAll(relay);
    relay.handler = handler;
    suspendFor(60_000);
    await advance(1);
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(1_000);
  });

  it('retries quickly when the network comes up 2 s after waking', async () => {
    const { fresh } = await connected();
    cutAll(relay);
    relay.down = true;
    suspendFor(300_000);
    await advance(2_000);
    relay.down = false;
    // No `online` event: the retries alone must find the network.
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(3_000);
  });

  it('connects at once when `online` follows the wake', async () => {
    const { fresh } = await connected();
    cutAll(relay);
    relay.down = true;
    suspendFor(300_000);
    await advance(2_000);
    relay.down = false;
    window.dispatchEvent(new Event('online'));
    await advance(1);
    expect(await timeUntil(fresh)).toBeLessThanOrEqual(500);
  });

  it('reconnects once for several wake events together', async () => {
    const { open } = await connected();
    cutAll(relay);
    suspendFor(120_000);
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(Object.assign(new Event('pageshow'), { persisted: true }));
    document.dispatchEvent(new Event('visibilitychange'));
    await advance(5_000);
    expect(open()).toBe(true);
    expect(relay.sockets).toHaveLength(2);
  });

  it('does not retry a rejected token', async () => {
    await connected();
    relay.sockets[0]!.serverClose(4403);
    await advance(1_000);
    expect(getAuthState(server.id).kind).toBe('token_rejected');
    const count = relay.sockets.length;
    suspendFor(120_000);
    await advance(30_000);
    expect(relay.sockets).toHaveLength(count);
  });

  it('keeps an active throttle', async () => {
    await connected();
    markThrottled(server.id, Date.now() + 300_000);
    relay.sockets[0]!.serverClose(1006);
    const count = relay.sockets.length;
    suspendFor(60_000);
    await advance(30_000);
    expect(relay.sockets).toHaveLength(count);
  });

  it('keeps the busy-relay (4409) minimum wait', async () => {
    await connected();
    relay.rejectWith = { code: 4409 };
    relay.sockets[0]!.serverClose(4409);
    const count = relay.sockets.length;
    suspendFor(1_000);
    await advance(3_000);
    expect(relay.sockets).toHaveLength(count);
  });

  it('does not loop on an offline machine after waking', async () => {
    await connected();
    relay.rejectWith = { code: 4503 };
    relay.sockets[0]!.serverClose(4503);
    await advance(300_000);
    const count = relay.sockets.length;
    for (let i = 0; i < 5; i += 1) {
      suspendFor(1_100);
      await advance(1_100);
    }
    await advance(14_000);
    expect(relay.sockets.length - count).toBeLessThanOrEqual(4);
  });

  it('never resends a request that was in flight', async () => {
    await connected();
    const transport = transportFor(server);
    const handler = relay.handler;
    relay.handler = (message, peer) => (message.t === 'http_request' ? undefined : handler(message, peer));
    const post = transport.request('POST', '/api/sessions', { headers: {}, body: '{}' });
    const failed = expect(post).rejects.toThrow('Connection lost');
    await advance(100);
    cutAll(relay);
    relay.handler = handler;
    suspendFor(120_000);
    await advance(10_000);
    await failed;
    const posts = relay.peers.flatMap((p) => p.received).filter((m) => m.t === 'http_request' && m.method === 'POST');
    expect(posts).toHaveLength(1);
  });

  it('treats a rejected token found after the wake as final', async () => {
    await connected();
    markTokenRejected(server.id);
    const count = relay.sockets.length;
    suspendFor(120_000);
    await advance(30_000);
    expect(relay.sockets.length).toBeLessThanOrEqual(count);
  });
});
