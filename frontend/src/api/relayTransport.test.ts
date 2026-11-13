import { afterEach, describe, expect, it, vi } from 'vitest';
import { toBase64, toBase64Url, utf8 } from '../relay/b64';
import type { RelayChannel } from '../relay/channel';
import { keyPairFromPrivate } from '../relay/noise';
import { upsertRelayServer } from '../store/servers';
import { RelayTransport } from './relayTransport';
import { DirectTransport } from './transport';
import { MISSING_PAIRING_MESSAGE, releaseTransport, transportFor } from './transportFor';

function fakeChannel(response: Record<string, unknown>) {
  const request = vi.fn().mockResolvedValue({ t: 'http_response', id: 1, ...response });
  return { channel: { request, openSocket: vi.fn(), dispose: vi.fn() } as unknown as RelayChannel, request };
}

describe('RelayTransport', () => {
  it('forwards only allow-listed headers and decodes base64 bodies', async () => {
    const { channel, request } = fakeChannel({ status: 200, headers: [['ETag', '"v1"']], body_b64: toBase64(utf8('{"a":"é"}')) });
    const transport = new RelayTransport(channel);
    const response = await transport.request('POST', '/api/sessions', {
      headers: { Accept: 'application/json', 'Content-Type': 'application/json', Authorization: 'Bearer x', Origin: 'o' },
      body: '{}',
    });
    expect(request.mock.calls[0]![0]).toEqual({
      method: 'POST',
      path: '/api/sessions',
      headers: [
        ['Accept', 'application/json'],
        ['Content-Type', 'application/json'],
      ],
      body: '{}',
    });
    expect(response.status).toBe(200);
    expect(response.headers.get('etag')).toBe('"v1"');
    expect(response.headers.get('retry-after')).toBeNull();
    expect(await response.text()).toBe('{"a":"é"}');
  });
});

describe('transportFor', () => {
  const relay = { relayUrl: 'https://relay.example', machineId: 'ab'.repeat(16), daemonKey: toBase64Url(keyPairFromPrivate(new Uint8Array(32).fill(3)).publicKey), deviceId: 'd' };
  const secrets = { clientToken: 't', devicePrivateKey: toBase64Url(new Uint8Array(32).fill(1)) };

  afterEach(() => releaseTransport('r1'));

  it('keeps direct servers on DirectTransport and caches one relay channel per server', async () => {
    expect(transportFor({ id: 'd1', name: 'd', baseUrl: 'http://127.0.0.1:4040' })).toBeInstanceOf(DirectTransport);
    const { server } = upsertRelayServer([], { name: 'Home', relay, secrets }, 'r1');
    const first = transportFor(server);
    expect(first).toBeInstanceOf(RelayTransport);
    expect(transportFor({ ...server })).toBe(first);
    const repaired = transportFor({ ...server, relaySecrets: { ...secrets, clientToken: 'new' } });
    expect(repaired).not.toBe(first);

    const missing = transportFor({ ...server, id: 'r2', relaySecrets: undefined });
    await expect(missing.request('GET', '/api/health', { headers: {} })).rejects.toThrow(MISSING_PAIRING_MESSAGE);
  });
});

describe('RelayTransport binary bodies', () => {
  it('returns raw bytes of base64 bodies (image downloads)', async () => {
    const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0xff, 0x00]);
    const { channel } = fakeChannel({ status: 200, headers: [['content-type', 'image/png']], body_b64: toBase64(bytes) });
    const response = await new RelayTransport(channel).request('GET', '/api/sessions/s/attachments/a.png', { headers: {} });
    expect(new Uint8Array(await response.arrayBuffer())).toEqual(bytes);
  });
});
