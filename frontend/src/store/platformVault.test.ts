import { beforeEach, describe, expect, it, vi } from 'vitest';

const native = { value: true };
const secure = new Map<string, string>();

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => native.value, getPlatform: () => (native.value ? 'android' : 'web') },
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
  vi.unstubAllGlobals();
});

/** Fake `window.webkit.messageHandlers.mahcodeMac` backed by a Map. */
function stubMacBridge() {
  const keychain = new Map<string, string>();
  const postMessage = vi.fn(async (message: Record<string, unknown>) => {
    const key = String(message.key);
    switch (message.op) {
      case 'storage.get':
        return keychain.get(key) ?? null;
      case 'storage.set':
        keychain.set(key, String(message.value));
        return true;
      case 'storage.remove':
        keychain.delete(key);
        return true;
      default:
        throw new Error('unknown op');
    }
  });
  vi.stubGlobal('window', { webkit: { messageHandlers: { mahcodeMac: { postMessage } } } });
  return { keychain, postMessage };
}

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

  it('uses the macOS Keychain bridge in the Mac app and remembers by default', async () => {
    native.value = false;
    const { keychain, postMessage } = stubMacBridge();
    const { platformVault, defaultRememberToken, isNativePlatform } = await import('./platformVault');
    expect(isNativePlatform()).toBe(false);
    expect(defaultRememberToken()).toBe(true);
    await platformVault().set('a', 'secret', true);
    expect(keychain.get('mahcode.token.v1.a')).toBe('secret');
    expect(await platformVault().get('a')).toBe('secret');
    await platformVault().setRelaySecrets('r', { clientToken: 'c', devicePrivateKey: 'k' });
    expect(await platformVault().getRelaySecrets('r')).toEqual({ clientToken: 'c', devicePrivateKey: 'k' });
    await platformVault().remove('a');
    expect(keychain.has('mahcode.token.v1.a')).toBe(false);
    expect(postMessage).toHaveBeenCalledWith({ op: 'storage.set', key: 'mahcode.token.v1.a', value: 'secret' });
    const { SecureStorage } = await import('@aparajita/capacitor-secure-storage');
    expect(SecureStorage.setItem).not.toHaveBeenCalled();
  });

  it('keeps non-remembered Mac tokens in memory only', async () => {
    native.value = false;
    const { keychain } = stubMacBridge();
    const { platformVault } = await import('./platformVault');
    await platformVault().set('a', 'secret', false);
    expect(keychain.size).toBe(0);
    expect(await platformVault().get('a')).toBe('secret');
  });

  it('surfaces Keychain write failures from the bridge', async () => {
    native.value = false;
    const { postMessage } = stubMacBridge();
    postMessage.mockRejectedValueOnce(new Error('keychain error'));
    const { platformVault } = await import('./platformVault');
    await expect(platformVault().set('a', 'secret', true)).rejects.toThrow();
  });
});
