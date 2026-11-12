import { describe, expect, it } from 'vitest';
import { initialSession, isStaleSession, lastSessionFor, rememberSession } from './lastSession';
import type { KeyValueStore } from './servers';

const A = '11111111-1111-1111-1111-111111111111';
const B = '22222222-2222-2222-2222-222222222222';

function memoryStore(): KeyValueStore & { map: Map<string, string> } {
  const map = new Map<string, string>();
  return {
    map,
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => void map.set(key, value),
    removeItem: (key) => void map.delete(key),
  };
}

describe('last session per server', () => {
  it('remembers sessions separately for each server', () => {
    const store = memoryStore();
    rememberSession(store, 'cloud', A);
    rememberSession(store, 'local', B);
    expect(lastSessionFor(store, 'cloud')).toBe(A);
    expect(lastSessionFor(store, 'local')).toBe(B);
    rememberSession(store, 'cloud', null);
    expect(lastSessionFor(store, 'cloud')).toBeNull();
  });

  it("prefers the server's own last session over another server's hash", () => {
    const store = memoryStore();
    rememberSession(store, 'local', B);
    expect(initialSession(store, 'local', A)).toBe(B);
    expect(initialSession(store, 'fresh', A)).toBe(A);
    expect(initialSession(store, 'fresh', null)).toBeNull();
  });

  it('ignores malformed stored values and missing or throwing storage', () => {
    const store = memoryStore();
    store.map.set('mahcode.lastSession.v1.x', 'not-a-session');
    expect(lastSessionFor(store, 'x')).toBeNull();
    expect(lastSessionFor(null, 'x')).toBeNull();
    const throwing: KeyValueStore = {
      getItem: () => {
        throw new Error('blocked');
      },
      setItem: () => {
        throw new Error('full');
      },
      removeItem: () => undefined,
    };
    expect(lastSessionFor(throwing, 'x')).toBeNull();
    expect(() => rememberSession(throwing, 'x', A)).not.toThrow();
  });

  it('flags an active id missing from the loaded list as stale, but not while loading', () => {
    expect(isStaleSession(A, [B])).toBe(true);
    expect(isStaleSession(A, [A, B])).toBe(false);
    expect(isStaleSession(A, null)).toBe(false);
    expect(isStaleSession(null, [])).toBe(false);
  });
});
