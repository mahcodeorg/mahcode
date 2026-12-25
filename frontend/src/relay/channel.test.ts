import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiClient, ApiError } from '../api/http';
import { RelayTransport } from '../api/relayTransport';
import { MahcodeSocket } from '../api/ws';
import { RELAY_REVOKED_MESSAGE, getAuthState, resetAuthStates } from '../store/authState';
import { RelayChannel, IDLE_TIMEOUT_MS, PING_INTERVAL_MS } from './channel';
import { FakeRelay, flush, type DaemonPeer } from './fakeRelay.testutil';
import { encodeMessage } from './framing';
import { keyPairFromPrivate } from './noise';
import { toHex } from './b64';

const NOW = Date.UTC(2026, 10, 12, 12, 0, 0);
const MID = '00112233445566778899aabbccddeeff';
const daemonKey = keyPairFromPrivate(new Uint8Array(32).fill(3));
const deviceKey = keyPairFromPrivate(new Uint8Array(32).fill(1));

function reply(message: Record<string, unknown>, peer: DaemonPeer, status = 200, body = '{"ok":true}', headers: [string, string][] = []) {
  peer.send({ t: 'http_response', id: message.id, status, headers: [['Content-Type', 'application/json'], ...headers], body });
}

let relay: FakeRelay;
let channel: RelayChannel;

function setup(handler?: FakeRelay['handler']) {
  relay = new FakeRelay({
    daemonKey,
    machineId: MID,
    handler: handler ?? ((message, peer) => message.t === 'http_request' && reply(message, peer)),
    admit: (key) => toHex(key) === toHex(deviceKey.publicKey),
  });
  channel = new RelayChannel({
    relayUrl: 'https://relay.example',
    machineId: MID,
    daemonKey: daemonKey.publicKey,
    deviceKey,
    clientToken: 'client-token',
    authKey: 'srv',
    factory: relay.factory,
  });
  const transport = new RelayTransport(channel);
  return { transport, api: new ApiClient({ id: 'srv', baseUrl: `https://relay.example/v1/connect/${MID}` }, transport) };
}

const settle = async () => {
  for (let i = 0; i < 5; i += 1) {
    await vi.advanceTimersByTimeAsync(0);
    await flush();
  }
};

async function failure(promise: Promise<unknown>): Promise<ApiError> {
  try {
    await promise;
  } catch (error) {
    expect(error).toBeInstanceOf(ApiError);
    return error as ApiError;
  }
  throw new Error('expected failure');
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
});

afterEach(() => {
  channel?.dispose();
  vi.useRealTimers();
  resetAuthStates();
});

describe('RelayChannel HTTP', () => {
  it('connects with the token subprotocol, handshakes, and round-trips a request', async () => {
    const { api } = setup((message, peer) => {
      if (message.t === 'http_request') reply(message, peer, 200, '{"version":"9.9.9"}');
    });
    const health = api.health();
    await settle();
    await expect(health).resolves.toEqual({ version: '9.9.9' });

    const ws = relay.sockets[0]!;
    expect(ws.url).toBe(`wss://relay.example/v1/connect/${MID}`);
    expect(ws.protocols).toEqual(['mahcode-relay.v1', 'mahcode-relay.token.client-token']);
    expect(ws.binaryType).toBe('arraybuffer');
    const request = relay.last.received[0]!;
    expect(request).toMatchObject({ t: 'http_request', method: 'GET', path: '/api/health', headers: [['Accept', 'application/json']] });
    expect(JSON.stringify(request)).not.toMatch(/authorization|bearer/i);
    expect(channel.machineName).toBe('Home');
  });

  it('sends JSON bodies, reuses the channel, and reassembles chunked responses', async () => {
    const big = JSON.stringify({ data: 'x'.repeat(200_000) });
    const { api } = setup((message, peer) => {
      if (message.t !== 'http_request') return;
      if (message.path === '/api/sessions') reply(message, peer, 200, big);
      else reply(message, peer, 201, JSON.stringify({ id: 'p1', echo: message.body }));
    });
    const created = api.createProject({ path: '/w' } as never);
    await settle();
    await expect(created).resolves.toEqual({ id: 'p1', echo: '{"path":"/w"}' });
    const sessions = api.listSessions();
    await settle();
    expect(await sessions).toEqual(JSON.parse(big));
    expect(relay.sockets).toHaveLength(1);
    expect(relay.last.received.map((m) => m.id)).toEqual([1, 2]);
  });

  it('feeds daemon 401 and 429 responses into the auth state', async () => {
    const { api } = setup((message, peer) => {
      if (message.t !== 'http_request') return;
      if (message.path === '/api/health') reply(message, peer, 429, '{}', [['Retry-After', '120']]);
      else reply(message, peer, 401, '{"error":"unauthorized"}');
    });
    const throttled = failure(api.health());
    await settle();
    expect((await throttled).status).toBe(429);
    expect(getAuthState('srv')).toEqual({ kind: 'throttled', until: NOW + 120_000 });

    vi.setSystemTime(NOW + 121_000);
    const rejected = failure(api.listSessions());
    await settle();
    expect((await rejected).message).toBe(RELAY_REVOKED_MESSAGE);
    expect(getAuthState('srv').kind).toBe('token_rejected');
  });

  it('sends cancel when a request is aborted by the client timeout', async () => {
    const { api } = setup(() => {});
    const pending = failure(api.health());
    await settle();
    await vi.advanceTimersByTimeAsync(8_000);
    expect((await pending).message).toBe('Cannot reach server (request timed out)');
    await flush();
    expect(relay.last.received.map((m) => m.t)).toEqual(['http_request', 'cancel']);
  });
});

describe('RelayChannel close codes', () => {
  it('maps 4403 to a terminal revoked state and never reconnects', async () => {
    const { api } = setup(() => {});
    const inflight = failure(api.listSessions());
    await settle();
    relay.last.ws.serverClose(4403, 'unknown_device');
    expect((await inflight).message).toBe('Connection lost');
    expect(getAuthState('srv').kind).toBe('token_rejected');

    const blocked = await failure(api.health());
    expect(blocked.message).toBe(RELAY_REVOKED_MESSAGE);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(relay.sockets).toHaveLength(1);
  });

  it('closes 4403 when the daemon does not know the device key', async () => {
    const { api } = setup();
    relay.admit = () => false;
    const error = failure(api.health());
    await settle();
    expect((await error).status).toBe(401);
    expect(getAuthState('srv').kind).toBe('token_rejected');
  });

  it('maps 4429 retry_after to a throttle', async () => {
    const { api } = setup();
    relay.rejectWith = { code: 4429, reason: 'retry_after=90' };
    const error = failure(api.health());
    await settle();
    expect((await error).status).toBe(429);
    expect(getAuthState('srv')).toEqual({ kind: 'throttled', until: NOW + 90_000 });
  });

  it('reports 4503 as offline and reconnects with a fresh handshake after backoff', async () => {
    const { api } = setup();
    relay.rejectWith = { code: 4503, reason: 'machine_offline' };
    const offline = failure(api.health());
    await settle();
    expect((await offline).message).toMatch(/offline/);
    expect(getAuthState('srv').kind).toBe('ok');

    relay.rejectWith = undefined;
    const again = api.health();
    await settle();
    await vi.advanceTimersByTimeAsync(1_000);
    await settle();
    await expect(again).resolves.toEqual({ ok: true });
    expect(relay.sockets).toHaveLength(2);
    expect(relay.peers[1]!.keys).not.toBeNull();
  });

  it('pings every 25 s and treats 75 s of silence as a dead channel', async () => {
    const { api } = setup();
    const first = api.health();
    await settle();
    await first;
    relay.handler = () => {};
    await vi.advanceTimersByTimeAsync(PING_INTERVAL_MS);
    await flush();
    expect(relay.last.received.some((m) => m.t === 'ping')).toBe(true);
    await vi.advanceTimersByTimeAsync(IDLE_TIMEOUT_MS + PING_INTERVAL_MS);
    expect(relay.last.ws.closedWith?.code).toBe(4000);
    expect(channel.isReady).toBe(false);
  });

  it('counts each chunk of a large response as life on a slow link', async () => {
    const { api } = setup();
    const first = api.health();
    await settle();
    await first;
    relay.handler = () => {};
    const slow = channel.request({ method: 'GET', path: '/api/health', headers: [] });
    await settle();
    const request = relay.last.received.at(-1)!;
    const chunks = encodeMessage({
      t: 'http_response',
      id: request.id as number,
      status: 200,
      headers: [['Content-Type', 'application/json']],
      body: JSON.stringify({ version: 'x'.repeat(300_000) }),
    });
    expect(chunks.length).toBeGreaterThan(4);
    // Far longer than the idle timeout in total, never that long between chunks.
    for (const plaintext of chunks) {
      await vi.advanceTimersByTimeAsync(IDLE_TIMEOUT_MS - PING_INTERVAL_MS);
      relay.last.ws.deliver(relay.last.keys!.send.encrypt(plaintext));
      await flush();
    }
    await settle();
    await expect(slow).resolves.toMatchObject({ status: 200 });
    expect(channel.isReady).toBe(true);
  });

  it('resets a silent channel so in-flight requests fail and the next one reconnects', async () => {
    const { api, transport } = setup();
    const first = api.health();
    await settle();
    await first;
    const answering = relay.handler;
    relay.handler = () => {};
    const stuck = failure(api.health());
    await settle();
    transport.recycle(5_000);
    expect(channel.isReady).toBe(true);
    await vi.advanceTimersByTimeAsync(5_000);
    transport.recycle(5_000);
    expect((await stuck).message).toBe('Connection lost');
    relay.handler = answering;
    const next = api.health();
    await vi.advanceTimersByTimeAsync(2_000);
    await settle();
    await next;
    expect(relay.sockets).toHaveLength(2);
  });

  it('closes 4400 on a tampered transport message', async () => {
    const { api } = setup((message, peer) => {
      if (message.t !== 'http_request') return;
      const ciphertext = peer.keys!.send.encrypt(Uint8Array.of(0, 123, 125));
      ciphertext[1] = ciphertext[1]! ^ 0xff;
      peer.ws.deliver(ciphertext);
    });
    const error = failure(api.health());
    await settle();
    expect((await error).message).toBe('Connection lost');
    expect(relay.last.ws.closedWith?.code).toBe(4400);
  });
});

describe('RelayChannel virtual sockets', () => {
  it('runs MahcodeSocket over the channel without a bearer subprotocol', async () => {
    const { transport } = setup((message, peer) => {
      if (message.t === 'ws_open') peer.send({ t: 'ws_opened', id: message.id, protocol: 'mahcode.v1' });
      if (message.t === 'ws_message') peer.send({ t: 'ws_message', id: message.id, text: '{"kind":"pong"}' });
    });
    const socket = new MahcodeSocket(`https://relay.example/v1/connect/${MID}`, undefined, { serverId: 'srv', transport });
    const received: unknown[] = [];
    socket.onMessage((m) => received.push(m));
    socket.connect();
    await settle();
    expect(socket.connectionState).toBe('open');
    const open = relay.last.received[0]!;
    expect(open).toEqual({ t: 'ws_open', id: 1, path: '/api/ws', protocols: ['mahcode.v1'] });

    socket.subscribe(null);
    await settle();
    expect(relay.last.received[1]).toEqual({ t: 'ws_message', id: 1, text: '{"command":"subscribe","session_id":null}' });
    expect(received).toEqual([{ kind: 'pong' }]);

    // Channel loss: the virtual socket closes and MahcodeSocket reopens through a new channel.
    relay.last.ws.serverClose(1001, 'going_away');
    await settle();
    expect(socket.connectionState).toBe('closed');
    await vi.advanceTimersByTimeAsync(20_000);
    await settle();
    expect(socket.connectionState).toBe('open');
    expect(relay.sockets.length).toBeGreaterThanOrEqual(2);
    socket.dispose();
    await flush();
    expect(relay.last.received.some((m) => m.t === 'ws_close')).toBe(true);
  });
});
