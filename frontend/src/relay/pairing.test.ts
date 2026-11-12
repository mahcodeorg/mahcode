import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fromBase64, toBase64Url, toHex } from './b64';
import { FakeRelay, flush, type DaemonPeer } from './fakeRelay.testutil';
import { fingerprint, keyPairFromPrivate, sas } from './noise';
import {
  PairingFailure,
  PairingLinkError,
  gateHash,
  parsePairingLink,
  sanitizeLabel,
  startPairing,
  type PairingLink,
} from './pairing';

const NOW = Date.UTC(2026, 10, 12, 12, 0, 0);
const MID = 'ffeeddccbbaa99887766554433221100';
const daemonKey = keyPairFromPrivate(new Uint8Array(32).fill(3));
const deviceKey = keyPairFromPrivate(new Uint8Array(32).fill(1));
const KEY = toBase64Url(daemonKey.publicKey);
const EXP = Math.floor(NOW / 1000) + 300;

function link(overrides: Record<string, string> = {}): string {
  const params: Record<string, string> = {
    v: '1',
    relay: 'https://relay.example.com',
    machine: MID,
    name: 'Home MacBook',
    key: KEY,
    code: '0123456789abcdef',
    exp: String(EXP),
    ...overrides,
  };
  return `mahcode://pair?${Object.entries(params)
    .map(([k, v]) => `${k}=${encodeURIComponent(v)}`)
    .join('&')}`;
}

describe('parsePairingLink', () => {
  it('parses a valid link', () => {
    expect(parsePairingLink(link({ extra: 'ignored' }), NOW)).toEqual({
      relayUrl: 'https://relay.example.com',
      machineId: MID,
      name: 'Home MacBook',
      daemonKey: KEY,
      code: '0123456789abcdef',
      expiresAt: EXP * 1000,
    });
    expect(parsePairingLink(link({ relay: 'http://127.0.0.1:8080/' }), NOW).relayUrl).toBe('http://127.0.0.1:8080');
  });

  it('rejects bad versions, schemes, ids, keys, codes and expired links', () => {
    const reason = (text: string) => {
      try {
        parsePairingLink(text, NOW);
      } catch (error) {
        expect(error).toBeInstanceOf(PairingLinkError);
        return (error as PairingLinkError).reason;
      }
      return 'ok';
    };
    expect(reason(link({ v: '2' }))).toBe('version');
    expect(reason(link({ exp: String(EXP - 400) }))).toBe('expired');
    expect(reason(link({ relay: 'http://relay.example' }))).toBe('invalid');
    expect(reason(link({ machine: 'xyz' }))).toBe('invalid');
    expect(reason(link({ key: 'AAAA' }))).toBe('invalid');
    expect(reason(link({ code: '0123456789abcdei' }))).toBe('invalid');
    expect(reason('https://example.com/pair?v=1')).toBe('invalid');
  });

  it('sanitizes the machine label', () => {
    expect(sanitizeLabel('\u001b[31mEvil‮ Mac\u0007')).toBe('Evil Mac');
    expect(parsePairingLink(link({ name: '' }), NOW).name).toBe('mahcode machine');
  });

  it('computes the documented gate hash input', () => {
    expect(gateHash('00112233445566778899aabbccddeeff', '0123456789abcdef')).toBe(
      '46db9afb6ea17216f701c5c945c5b0038441201c6d01c339ebc2cf87ea72b248',
    );
  });
});

describe('startPairing', () => {
  let relay: FakeRelay;
  let parsed: PairingLink;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
    parsed = parsePairingLink(link(), NOW);
  });

  afterEach(() => vi.useRealTimers());

  function pair(handler: (message: Record<string, unknown>, peer: DaemonPeer) => void) {
    relay = new FakeRelay({ daemonKey, machineId: MID, purpose: 'pair', handler });
    const events = { onSecured: vi.fn(), onWaitingApproval: vi.fn() };
    const handle = startPairing(parsed, { deviceName: 'Pixel', platform: 'android', factory: relay.factory, deviceKey }, events);
    return { handle, events };
  }

  const settle = async () => {
    await vi.advanceTimersByTimeAsync(0);
    await flush(20);
  };

  it('pairs: gate subprotocol, SAS, approval with token', async () => {
    const { handle, events } = pair((message, peer) => {
      if (message.t !== 'pair_request') return;
      peer.send({ t: 'pair_status', status: 'waiting_approval' });
      peer.send({
        t: 'pair_result',
        status: 'approved',
        device_id: 'abcdef0123456789',
        client_token: 'tok-123',
        machine_id: MID,
        machine_name: 'Home MacBook',
      });
    });
    await settle();
    const result = await handle.result;

    const ws = relay.sockets[0]!;
    expect(ws.url).toBe(`wss://relay.example.com/v1/pair/${MID}`);
    expect(ws.protocols).toEqual(['mahcode-relay.v1', `mahcode-relay.pair.${gateHash(MID, '0123456789abcdef')}`]);
    expect(relay.last.received[0]).toEqual({
      t: 'pair_request',
      v: 1,
      code: '0123456789abcdef',
      device_name: 'Pixel',
      platform: 'android',
    });
    const expectedSas = sas(relay.last.keys!.handshakeHash);
    expect(events.onWaitingApproval).toHaveBeenCalledWith({ fingerprint: fingerprint(deviceKey.publicKey), sas: expectedSas });
    expect(result).toEqual({
      machineName: 'Home MacBook',
      relay: { relayUrl: 'https://relay.example.com', machineId: MID, daemonKey: KEY, deviceId: 'abcdef0123456789' },
      secrets: { clientToken: 'tok-123', devicePrivateKey: toBase64Url(deviceKey.privateKey) },
    });
    expect(toHex(fromBase64(result.secrets.devicePrivateKey))).toBe(toHex(deviceKey.privateKey));
    expect(toHex(relay.last.initiatorStatic!)).toBe(toHex(deviceKey.publicKey));
  });

  it.each([
    ['rejected', 'rejected'],
    ['bad_code', 'bad_code'],
    ['busy', 'busy'],
    ['weird', 'error'],
  ])('maps pair_result %s to a %s failure', async (status, kind) => {
    const { handle } = pair((message, peer) => {
      if (message.t === 'pair_request') peer.send({ t: 'pair_result', status });
    });
    const outcome = handle.result.catch((error: unknown) => error);
    await settle();
    const error = (await outcome) as PairingFailure;
    expect(error).toBeInstanceOf(PairingFailure);
    expect(error.kind).toBe(kind);
  });

  it('maps relay close codes 4408 and 4429', async () => {
    const first = pair(() => {});
    relay.rejectWith = { code: 4408 };
    const expired = first.handle.result.catch((error: unknown) => error);
    await settle();
    expect(((await expired) as PairingFailure).kind).toBe('expired');

    const second = pair(() => {});
    relay.rejectWith = { code: 4429, reason: 'retry_after=120' };
    const throttled = second.handle.result.catch((error: unknown) => error);
    await settle();
    const error = (await throttled) as PairingFailure;
    expect(error.kind).toBe('throttled');
    expect(error.message).toMatch(/retry in 2 min/);
  });

  it('rejects an approval for a different machine', async () => {
    const { handle } = pair((message, peer) => {
      if (message.t === 'pair_request') {
        peer.send({ t: 'pair_result', status: 'approved', device_id: 'd', client_token: 't', machine_id: '0'.repeat(32) });
      }
    });
    const outcome = handle.result.catch((error: unknown) => error);
    await settle();
    expect(((await outcome) as PairingFailure).kind).toBe('error');
  });
});
