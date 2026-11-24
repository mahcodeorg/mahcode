import { describe, expect, it } from 'vitest';
import { DEFAULT_SETTINGS, SETTINGS_KEY, loadAppSettings, saveAppSettings } from './appSettings';
import type { KeyValueStore } from './servers';

function memoryStore(initial: Record<string, string> = {}): KeyValueStore {
  const map = new Map<string, string>(Object.entries(initial));
  return {
    getItem: (k) => map.get(k) ?? null,
    setItem: (k, v) => void map.set(k, v),
    removeItem: (k) => void map.delete(k),
  };
}

describe('appSettings', () => {
  it('returns defaults when storage is empty or corrupt', () => {
    expect(loadAppSettings(null)).toEqual(DEFAULT_SETTINGS);
    expect(loadAppSettings(memoryStore())).toEqual(DEFAULT_SETTINGS);
    expect(loadAppSettings(memoryStore({ [SETTINGS_KEY]: '{bad-json' }))).toEqual(DEFAULT_SETTINGS);
  });

  it('sanitizes invalid fields and preserves valid ones', () => {
    const store = memoryStore({
      [SETTINGS_KEY]: JSON.stringify({ theme: 'neon', fontSize: 'large', sendOnEnter: false }),
    });
    expect(loadAppSettings(store)).toEqual({
      theme: 'system',
      fontSize: 'large',
      sendOnEnter: false,
    });
  });

  it('round-trips saved settings', () => {
    const store = memoryStore();
    const next = { theme: 'dark' as const, fontSize: 'compact' as const, sendOnEnter: false };
    saveAppSettings(store, next);
    expect(loadAppSettings(store)).toEqual(next);
  });
});
