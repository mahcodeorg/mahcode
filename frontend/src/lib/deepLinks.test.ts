import { describe, expect, it, vi } from 'vitest';

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => false },
}));

import { MAC_DEEP_LINK_EVENT, isPairingUrl, listenMacPairingLinks } from './deepLinks';

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

function bridgeWith(buffered: unknown) {
  return { postMessage: vi.fn(async () => buffered) };
}

describe('isPairingUrl', () => {
  it('accepts only mahcode://pair links', () => {
    expect(isPairingUrl('mahcode://pair?relay=x')).toBe(true);
    expect(isPairingUrl('MAHCODE://pair/')).toBe(true);
    expect(isPairingUrl('mahcode://pairing')).toBe(false);
    expect(isPairingUrl('https://pair')).toBe(false);
  });
});

describe('listenMacPairingLinks', () => {
  it('drains links buffered before the page was ready', async () => {
    const target = new EventTarget();
    const bridge = bridgeWith(['mahcode://pair?a=1', 'mahcode://other', 42]);
    const onLink = vi.fn();
    listenMacPairingLinks(bridge, target as unknown as Window, onLink);
    await flush();
    expect(bridge.postMessage).toHaveBeenCalledWith({ op: 'links.drain' });
    expect(onLink.mock.calls).toEqual([['mahcode://pair?a=1']]);
  });

  it('delivers links pushed as window events after draining', async () => {
    const target = new EventTarget();
    const onLink = vi.fn();
    const stop = listenMacPairingLinks(bridgeWith([]), target as unknown as Window, onLink);
    await flush();
    target.dispatchEvent(new CustomEvent(MAC_DEEP_LINK_EVENT, { detail: 'mahcode://pair?b=2' }));
    target.dispatchEvent(new CustomEvent(MAC_DEEP_LINK_EVENT, { detail: 'javascript:alert(1)' }));
    expect(onLink.mock.calls).toEqual([['mahcode://pair?b=2']]);
    stop();
    target.dispatchEvent(new CustomEvent(MAC_DEEP_LINK_EVENT, { detail: 'mahcode://pair?c=3' }));
    expect(onLink).toHaveBeenCalledTimes(1);
  });

  it('registers the listener before asking the native side to drain', () => {
    const order: string[] = [];
    const target = { addEventListener: vi.fn(() => order.push('listen')), removeEventListener: vi.fn() };
    const bridge = { postMessage: vi.fn(async () => (order.push('drain'), [])) };
    listenMacPairingLinks(bridge, target as unknown as Window, vi.fn());
    expect(order).toEqual(['listen', 'drain']);
  });

  it('ignores a failed drain and drops links after unsubscribe', async () => {
    const target = new EventTarget();
    const onLink = vi.fn();
    const failing = { postMessage: vi.fn(async () => Promise.reject(new Error('gone'))) };
    listenMacPairingLinks(failing, target as unknown as Window, onLink)();
    const late = bridgeWith(['mahcode://pair?late=1']);
    listenMacPairingLinks(late, target as unknown as Window, onLink)();
    await flush();
    expect(onLink).not.toHaveBeenCalled();
  });
});
