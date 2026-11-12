import { describe, expect, it } from 'vitest';
import { createServerRepo } from './serverRepo';
import { SERVERS_KEY, loadServers, memoryStore, needsToken, updateServer, upsertRelayServer, type ServerConfig } from './servers';
import { RELAY_KEY_PREFIX, createTokenVault, memoryBackend } from './tokenVault';

const relay = { relayUrl: 'https://relay.example', machineId: 'ab'.repeat(16), daemonKey: 'K'.repeat(43), deviceId: '0123456789abcdef' };
const secrets = { clientToken: 'client-secret', devicePrivateKey: 'P'.repeat(43) };

describe('relay server entries', () => {
  it('adds, then replaces the entry for the same machine on re-pairing', () => {
    const first = upsertRelayServer([], { name: 'Home (via relay)', relay, secrets }, 'id1');
    expect(first.server).toMatchObject({
      id: 'id1',
      kind: 'relay',
      baseUrl: `https://relay.example/v1/connect/${relay.machineId}`,
      hasToken: true,
    });
    const again = upsertRelayServer(first.servers, { name: 'Home (via relay)', relay: { ...relay, deviceId: 'ffff' }, secrets }, 'id2');
    expect(again.servers).toHaveLength(1);
    expect(again.server.id).toBe('id1');
    expect(again.server.relay?.deviceId).toBe('ffff');
  });

  it('only renames relay entries on update and needs secrets to connect', () => {
    const { servers } = upsertRelayServer([], { name: 'Home', relay, secrets }, 'id1');
    const [renamed] = updateServer(servers, 'id1', { name: 'Office', baseUrl: 'http://evil', token: 'x' });
    expect(renamed).toMatchObject({ name: 'Office', kind: 'relay', relay });
    expect(renamed!.token).toBeUndefined();
    expect(needsToken(renamed!)).toBe(false);
    expect(needsToken({ ...renamed!, relaySecrets: undefined })).toBe(true);
  });

  it('validates stored relay metadata', () => {
    const store = memoryStore({
      [SERVERS_KEY]: JSON.stringify([
        { id: 'a', name: 'ok', baseUrl: 'https://r', kind: 'relay', relay },
        { id: 'b', name: 'no relay info', baseUrl: 'https://r', kind: 'relay' },
        { id: 'c', name: 'bad kind', baseUrl: 'https://r', kind: 'tunnel' },
        { id: 'd', name: 'direct', baseUrl: 'http://127.0.0.1:4040' },
      ]),
    });
    expect(loadServers(store).map((s) => s.id)).toEqual(['a', 'd']);
  });

  it('keeps secrets out of the list and in the persistent vault', async () => {
    const meta = memoryStore();
    const persistent = memoryBackend();
    const repo = createServerRepo(meta, createTokenVault(persistent, memoryBackend()));
    const { servers, server } = upsertRelayServer([], { name: 'Home', relay, secrets }, 'id1');
    await expect(repo.persist(servers, server)).resolves.toBe(true);

    expect(meta.getItem(SERVERS_KEY)).not.toContain('client-secret');
    expect(meta.getItem(SERVERS_KEY)).not.toContain('P'.repeat(43));
    expect(JSON.parse((await persistent.getItem(RELAY_KEY_PREFIX + 'id1'))!)).toEqual(secrets);

    const loaded: ServerConfig[] = await repo.loadAll();
    expect(loaded[0]).toMatchObject({ id: 'id1', kind: 'relay', relay, relaySecrets: secrets });

    await repo.forget('id1');
    expect(await persistent.getItem(RELAY_KEY_PREFIX + 'id1')).toBeNull();
  });
});
