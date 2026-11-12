import { describe, expect, it } from 'vitest';
import { memoryStore } from './servers';
import { asyncStore, createTokenVault, memoryBackend, TOKEN_KEY_PREFIX, type AsyncKeyValue } from './tokenVault';

const failing: AsyncKeyValue = {
  getItem: () => Promise.reject(new Error('osError')),
  setItem: () => Promise.reject(new Error('osError')),
  removeItem: () => Promise.reject(new Error('osError')),
};

describe('createTokenVault', () => {
  it('stores remembered tokens persistently and others ephemerally', async () => {
    const local = memoryStore();
    const session = memoryStore();
    const vault = createTokenVault(asyncStore(local), asyncStore(session));

    await vault.set('a', 'tok-a', true);
    await vault.set('b', 'tok-b', false);
    expect(local.getItem(TOKEN_KEY_PREFIX + 'a')).toBe('tok-a');
    expect(session.getItem(TOKEN_KEY_PREFIX + 'a')).toBeNull();
    expect(session.getItem(TOKEN_KEY_PREFIX + 'b')).toBe('tok-b');
    expect(local.getItem(TOKEN_KEY_PREFIX + 'b')).toBeNull();
    expect(await vault.get('a')).toBe('tok-a');
    expect(await vault.get('b')).toBe('tok-b');
    expect(await vault.get('c')).toBeNull();
  });

  it('moves a token between backends when the remember flag flips', async () => {
    const local = memoryStore();
    const session = memoryStore();
    const vault = createTokenVault(asyncStore(local), asyncStore(session));
    await vault.set('a', 't', true);
    await vault.set('a', 't', false);
    expect(local.getItem(TOKEN_KEY_PREFIX + 'a')).toBeNull();
    expect(session.getItem(TOKEN_KEY_PREFIX + 'a')).toBe('t');
  });

  it('forgets an ephemeral token when the session ends', async () => {
    const local = memoryStore();
    await createTokenVault(asyncStore(local), memoryBackend()).set('a', 't', false);
    expect(await createTokenVault(asyncStore(local), memoryBackend()).get('a')).toBeNull();
  });

  it('removes from both backends', async () => {
    const local = memoryStore();
    const session = memoryStore();
    const vault = createTokenVault(asyncStore(local), asyncStore(session));
    local.setItem(TOKEN_KEY_PREFIX + 'a', 'x');
    session.setItem(TOKEN_KEY_PREFIX + 'a', 'y');
    await vault.remove('a');
    expect(await vault.get('a')).toBeNull();
  });

  it('reports write failures but never throws on reads or removes', async () => {
    const vault = createTokenVault(failing, memoryBackend());
    await expect(vault.set('a', 't', true)).rejects.toThrow();
    expect(await vault.get('a')).toBeNull();
    await expect(vault.remove('a')).resolves.toBeUndefined();
    await expect(createTokenVault(asyncStore(null), asyncStore(null)).set('a', 't', true)).rejects.toThrow();
  });
});
