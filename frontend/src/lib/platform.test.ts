import { afterEach, describe, expect, it, vi } from 'vitest';

const native = { value: false, platform: 'android' };

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => native.value, getPlatform: () => (native.value ? native.platform : 'web') },
}));

import { currentPlatform, hasSecureStorage, isCapacitorNative, macBridge } from './platform';

function stubMacBridge() {
  const bridge = { postMessage: vi.fn(async () => null) };
  vi.stubGlobal('window', { webkit: { messageHandlers: { mahcodeMac: bridge } } });
  return bridge;
}

afterEach(() => {
  native.value = false;
  native.platform = 'android';
  vi.unstubAllGlobals();
});

describe('platform detection', () => {
  it('is web in a plain browser (or without window)', () => {
    expect(currentPlatform()).toBe('web');
    vi.stubGlobal('window', {});
    expect(currentPlatform()).toBe('web');
    expect(macBridge()).toBeNull();
    expect(hasSecureStorage()).toBe(false);
  });

  it('is android inside Capacitor', () => {
    native.value = true;
    expect(currentPlatform()).toBe('android');
    expect(isCapacitorNative()).toBe(true);
    expect(hasSecureStorage()).toBe(true);
  });

  it('is ios inside the Capacitor iOS app', () => {
    native.value = true;
    native.platform = 'ios';
    expect(currentPlatform()).toBe('ios');
    expect(hasSecureStorage()).toBe(true);
  });

  it('is macos when the mahcodeMac bridge is present', () => {
    const bridge = stubMacBridge();
    expect(currentPlatform()).toBe('macos');
    expect(macBridge()).toBe(bridge);
    expect(isCapacitorNative()).toBe(false);
    expect(hasSecureStorage()).toBe(true);
  });

  it('ignores other WebKit message handlers (e.g. iOS Capacitor bridge)', () => {
    vi.stubGlobal('window', { webkit: { messageHandlers: { bridge: { postMessage: () => undefined } } } });
    expect(currentPlatform()).toBe('web');
    vi.stubGlobal('window', { webkit: { messageHandlers: { mahcodeMac: {} } } });
    expect(macBridge()).toBeNull();
  });
});
