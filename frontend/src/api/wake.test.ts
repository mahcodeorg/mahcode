// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { onWake, resetWake, type Wake } from './wake';

const native = vi.hoisted(() => ({ change: null as ((state: { isActive: boolean }) => void) | null, removed: 0 }));
vi.mock('../store/platformVault', () => ({ isNativePlatform: () => true }));
vi.mock('@capacitor/app', () => ({
  App: {
    addListener: (_event: string, listener: (state: { isActive: boolean }) => void) => {
      native.change = listener;
      return Promise.resolve({ remove: () => void (native.removed += 1) });
    },
  },
}));

const wakes: Wake[] = [];
let off: () => void;

beforeEach(async () => {
  wakes.length = 0;
  off = onWake((wake) => wakes.push(wake));
  await vi.waitFor(() => expect(native.change).not.toBeNull());
  vi.useFakeTimers();
});
afterEach(() => {
  off();
  resetWake();
  native.change = null;
  vi.useRealTimers();
});

const awayFor = (ms: number) => {
  native.change!({ isActive: false });
  vi.setSystemTime(Date.now() + ms);
  native.change!({ isActive: true });
};

describe('onWake', () => {
  it('reports the native app returning, merged with the page events', () => {
    awayFor(60_000);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(wakes).toEqual([{ replace: true }]);
  });

  it('does not ask to replace after a brief switch', () => {
    awayFor(2_000);
    expect(wakes).toEqual([{ replace: false }]);
  });

  it('escalates when the network event follows a brief switch', () => {
    awayFor(2_000);
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(new Event('online'));
    expect(wakes).toEqual([{ replace: false }, { replace: true }]);
  });

  it('removes the native listener with the last subscriber', () => {
    const before = native.removed;
    off();
    expect(native.removed).toBe(before + 1);
  });
});
