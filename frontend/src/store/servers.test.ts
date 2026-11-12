import { describe, expect, it } from 'vitest';
import {
  addServer,
  loadLastModel,
  loadSelectedServerId,
  loadServers,
  memoryStore,
  needsToken,
  normalizeBaseUrl,
  removeServer,
  saveLastModel,
  saveSelectedServerId,
  saveServers,
  SERVERS_KEY,
  updateServer,
  validateDraft,
  type KeyValueStore,
} from './servers';

const throwingStore: KeyValueStore = {
  getItem: () => {
    throw new Error('SecurityError');
  },
  setItem: () => {
    throw new Error('QuotaExceededError');
  },
  removeItem: () => {
    throw new Error('SecurityError');
  },
};

describe('normalizeBaseUrl', () => {
  it('adds a scheme and strips trailing slashes', () => {
    expect(normalizeBaseUrl(' 192.168.1.10:4040/ ')).toBe('http://192.168.1.10:4040');
    expect(normalizeBaseUrl('https://dev.example.com///')).toBe('https://dev.example.com');
    expect(normalizeBaseUrl('')).toBe('');
  });
});

describe('validateDraft', () => {
  it('requires a name and a valid http(s) URL', () => {
    expect(validateDraft({ name: '', baseUrl: 'http://x' })).toMatch(/Name/);
    expect(validateDraft({ name: 'a', baseUrl: '' })).toMatch(/Base URL/);
    expect(validateDraft({ name: 'a', baseUrl: 'ftp://host' })).toMatch(/http/);
    expect(validateDraft({ name: 'a', baseUrl: 'localhost:4040' })).toBeNull();
  });

  it('refuses a token for a cleartext remote URL', () => {
    expect(validateDraft({ name: 'a', baseUrl: 'http://192.168.1.10:4040', token: 't' })).toMatch(/HTTPS or to localhost/);
    expect(validateDraft({ name: 'a', baseUrl: 'http://192.168.1.10:4040', token: '  ' })).toBeNull();
    expect(validateDraft({ name: 'a', baseUrl: 'https://dev.example.com', token: 't' })).toBeNull();
    expect(validateDraft({ name: 'a', baseUrl: '127.0.0.1:4040', token: 't' })).toBeNull();
  });
});

describe('server list CRUD + persistence', () => {
  it('round-trips metadata through storage but never writes tokens', () => {
    const store = memoryStore();
    let servers = addServer([], { name: ' Home ', baseUrl: 'https://10.0.0.2:4040/', token: ' secret ', rememberToken: true }, 'a');
    servers = addServer(servers, { name: 'Laptop', baseUrl: 'http://127.0.0.1:4040', token: '' }, 'b');
    expect(servers[0]!.token).toBe('secret');
    expect(saveServers(store, servers)).toBe(true);

    expect(store.getItem(SERVERS_KEY)).not.toContain('secret');
    const loaded = loadServers(store);
    expect(loaded).toEqual([
      { id: 'a', name: 'Home', baseUrl: 'https://10.0.0.2:4040', rememberToken: true, hasToken: true },
      { id: 'b', name: 'Laptop', baseUrl: 'http://127.0.0.1:4040', rememberToken: false, hasToken: false },
    ]);
    expect(needsToken(loaded[0]!)).toBe(true);
    expect(needsToken(loaded[1]!)).toBe(false);
  });

  it('updates and removes by id', () => {
    const servers = addServer(addServer([], { name: 'A', baseUrl: 'http://a' }, '1'), { name: 'B', baseUrl: 'http://b' }, '2');
    const updated = updateServer(servers, '2', { name: 'B2', baseUrl: 'http://b2/', token: 't' });
    expect(updated[1]).toEqual({ id: '2', name: 'B2', baseUrl: 'http://b2', token: 't', rememberToken: false, hasToken: true });
    expect(updated[0]).toBe(servers[0]);
    expect(removeServer(updated, '1').map((s) => s.id)).toEqual(['2']);
  });

  it('ignores corrupt or malformed stored data', () => {
    expect(loadServers(memoryStore({ [SERVERS_KEY]: '{not json' }))).toEqual([]);
    expect(loadServers(memoryStore({ [SERVERS_KEY]: '{"a":1}' }))).toEqual([]);
    const mixed = JSON.stringify([{ id: 'x', name: 'ok', baseUrl: 'http://x' }, { id: 1 }, null]);
    expect(loadServers(memoryStore({ [SERVERS_KEY]: mixed }))).toEqual([{ id: 'x', name: 'ok', baseUrl: 'http://x' }]);
  });

  it('never throws when storage is unavailable', () => {
    expect(loadServers(null)).toEqual([]);
    expect(loadServers(throwingStore)).toEqual([]);
    expect(saveServers(throwingStore, [])).toBe(false);
    expect(saveServers(null, [])).toBe(false);
    expect(loadSelectedServerId(throwingStore)).toBeNull();
    expect(() => saveSelectedServerId(throwingStore, 'a')).not.toThrow();
    expect(loadLastModel(throwingStore, 'a')).toBeNull();
    expect(() => saveLastModel(throwingStore, 'a', 'm')).not.toThrow();
  });

  it('remembers the selected server and last model per server', () => {
    const store = memoryStore();
    saveSelectedServerId(store, 'a');
    expect(loadSelectedServerId(store)).toBe('a');
    saveSelectedServerId(store, null);
    expect(loadSelectedServerId(store)).toBeNull();

    saveLastModel(store, 'a', 'anthropic/claude');
    saveLastModel(store, 'b', 'openai/gpt');
    expect(loadLastModel(store, 'a')).toBe('anthropic/claude');
    expect(loadLastModel(store, 'b')).toBe('openai/gpt');
    expect(loadLastModel(store, 'c')).toBeNull();
  });
});
