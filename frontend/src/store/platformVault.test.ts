import { beforeEach, describe, expect, it, vi } from 'vitest';

const native = { value: true };
const secure = new Map<string, string>();

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => native.value },
}));

vi.mock('@aparajita/capacitor-secure-storage', () => ({
  SecureStorage: {
    getItem: vi.fn(async (key: string) => secure.get(key) ?? null),
    setItem: vi.fn(async (key: string, value: string) => void secure.set(key, value)),
    removeItem: vi.fn(async (key: string) => void secure.delete(key)),
  },
}));

beforeEach(() => {
  secure.clear();
  vi.clearAllMocks();
  vi.resetModules();
});

describe('platformVault', () => {
  it('uses Keystore-backed secure storage on native and remembers by default', async () => {
    native.value = true;
    const { platformVault, defaultRememberToken } = await import('./platformVault');
    expect(defaultRememberToken()).toBe(true);
    await platformVault().set('a', 'secret', true);
    expect(secure.get('mahcode.token.v1.a')).toBe('secret');
    expect(await platformVault().get('a')).toBe('secret');
    await platformVault().remove('a');
    expect(secure.size).toBe(0);
  });

  it('keeps non-remembered native tokens in memory only', async () => {
    native.value = true;
    const { platformVault } = await import('./platformVault');
    await platformVault().set('a', 'secret', false);
    expect(secure.size).toBe(0);
    expect(await platformVault().get('a')).toBe('secret');
  });

  it('does not touch secure storage on the web and defaults to not remembering', async () => {
    native.value = false;
    const { platformVault, defaultRememberToken } = await import('./platformVault');
    expect(defaultRememberToken()).toBe(false);
    await expect(platformVault().get('a')).resolves.toBeNull();
    const { SecureStorage } = await import('@aparajita/capacitor-secure-storage');
    expect(SecureStorage.getItem).not.toHaveBeenCalled();
  });
});
