import { describe, expect, it } from 'vitest';
import {
  addServer,
  loadLastModel,
  loadSelectedServerId,
  loadServers,
  memoryStore,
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
});

describe('server list CRUD + persistence', () => {
  it('round-trips through storage', () => {
    const store = memoryStore();
    let servers = addServer([], { name: ' Home ', baseUrl: '10.0.0.2:4040/', token: ' secret ' }, 'a');
    servers = addServer(servers, { name: 'Laptop', baseUrl: 'http://127.0.0.1:4040', token: '' }, 'b');
    expect(saveServers(store, servers)).toBe(true);

    const loaded = loadServers(store);
    expect(loaded).toEqual([
      { id: 'a', name: 'Home', baseUrl: 'http://10.0.0.2:4040', token: 'secret' },
      { id: 'b', name: 'Laptop', baseUrl: 'http://127.0.0.1:4040' },
    ]);
    expect('token' in loaded[1]!).toBe(false);
  });

  it('updates and removes by id', () => {
    const servers = addServer(addServer([], { name: 'A', baseUrl: 'http://a' }, '1'), { name: 'B', baseUrl: 'http://b' }, '2');
    const updated = updateServer(servers, '2', { name: 'B2', baseUrl: 'http://b2/', token: 't' });
    expect(updated[1]).toEqual({ id: '2', name: 'B2', baseUrl: 'http://b2', token: 't' });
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
