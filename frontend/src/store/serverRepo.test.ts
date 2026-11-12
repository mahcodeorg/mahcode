import { describe, expect, it } from 'vitest';
import { createServerRepo } from './serverRepo';
import { addServer, loadServers, memoryStore, SERVERS_KEY, updateServer } from './servers';
import { asyncStore, createTokenVault, memoryBackend, TOKEN_KEY_PREFIX, type AsyncKeyValue } from './tokenVault';

function setup(initial: Record<string, string> = {}, secure: AsyncKeyValue = memoryBackend()) {
  const meta = memoryStore(initial);
  const vault = createTokenVault(secure, memoryBackend());
  return { meta, secure, vault, repo: createServerRepo(meta, vault) };
}

const legacy = JSON.stringify([
  { id: 'a', name: 'Home', baseUrl: 'https://home', token: 'legacy-secret' },
  { id: 'b', name: 'Local', baseUrl: 'http://127.0.0.1:4040' },
]);

describe('createServerRepo migration', () => {
  it('moves legacy plaintext tokens into the vault and deletes them from storage', async () => {
    const { meta, secure, repo } = setup({ [SERVERS_KEY]: legacy });
    const servers = await repo.loadAll();

    expect(servers[0]).toMatchObject({ id: 'a', token: 'legacy-secret', rememberToken: true, hasToken: true });
    expect(servers[1]).toMatchObject({ id: 'b' });
    expect(servers[1]!.token).toBeUndefined();
    expect(meta.getItem(SERVERS_KEY)).not.toContain('legacy-secret');
    expect(await secure.getItem(TOKEN_KEY_PREFIX + 'a')).toBe('legacy-secret');

    // Second launch: nothing left to migrate, token still comes from the vault.
    const again = await repo.loadAll();
    expect(again[0]!.token).toBe('legacy-secret');
  });

  it('keeps legacy tokens in place when the vault cannot store them', async () => {
    const broken: AsyncKeyValue = { ...memoryBackend(), setItem: () => Promise.reject(new Error('osError')) };
    const { meta, repo } = setup({ [SERVERS_KEY]: legacy }, broken);
    const servers = await repo.loadAll();
    expect(servers[0]!.token).toBe('legacy-secret');
    expect(meta.getItem(SERVERS_KEY)).toBe(legacy);
  });
});

describe('createServerRepo persistence', () => {
  it('persists metadata without tokens and syncs the changed token', async () => {
    const { meta, secure, repo } = setup();
    const servers = addServer([], { name: 'Box', baseUrl: 'https://box', token: 'tok', rememberToken: true }, 'x');
    expect(await repo.persist(servers, servers[0])).toBe(true);
    expect(meta.getItem(SERVERS_KEY)).not.toContain('tok');
    expect(await secure.getItem(TOKEN_KEY_PREFIX + 'x')).toBe('tok');
    expect((await repo.loadAll())[0]!.token).toBe('tok');

    const cleared = updateServer(servers, 'x', { name: 'Box', baseUrl: 'https://box', token: '' });
    await repo.persist(cleared, cleared[0]);
    expect(await secure.getItem(TOKEN_KEY_PREFIX + 'x')).toBeNull();
  });

  it('keeps a non-remembered token out of persistent storage', async () => {
    const meta = memoryStore();
    const local = memoryStore();
    const session = memoryStore();
    const repo = createServerRepo(meta, createTokenVault(asyncStore(local), asyncStore(session)));
    const servers = addServer([], { name: 'Web', baseUrl: 'https://box', token: 'tok', rememberToken: false }, 'w');
    await repo.persist(servers, servers[0]);
    expect(local.getItem(TOKEN_KEY_PREFIX + 'w')).toBeNull();

    // Tab closed: sessionStorage is gone, the server needs its token again.
    const reopened = createServerRepo(meta, createTokenVault(asyncStore(local), asyncStore(memoryStore())));
    const [server] = await reopened.loadAll();
    expect(server).toMatchObject({ id: 'w', hasToken: true });
    expect(server!.token).toBeUndefined();
    expect(loadServers(meta)[0]!.token).toBeUndefined();
  });

  it('reports a failed token write and forgets tokens on delete', async () => {
    const broken: AsyncKeyValue = { ...memoryBackend(), setItem: () => Promise.reject(new Error('osError')) };
    const { repo } = setup({}, broken);
    const servers = addServer([], { name: 'B', baseUrl: 'https://b', token: 't', rememberToken: true }, 'b');
    expect(await repo.persist(servers, servers[0])).toBe(false);

    const ok = setup();
    await ok.repo.persist(servers, servers[0]);
    await ok.repo.forget('b');
    expect(await ok.secure.getItem(TOKEN_KEY_PREFIX + 'b')).toBeNull();
  });
});
