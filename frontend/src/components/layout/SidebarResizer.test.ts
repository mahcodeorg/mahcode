import { describe, expect, it } from 'vitest';
import {
  SIDEBAR_DEFAULT,
  SIDEBAR_MAX,
  SIDEBAR_MIN,
  SIDEBAR_WIDTH_KEY,
  clampSidebarWidth,
  readSidebarWidth,
  writeSidebarWidth,
} from './SidebarResizer';

function memoryStore(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
    data,
  };
}

describe('clampSidebarWidth', () => {
  it('keeps widths inside the min/max range', () => {
    expect(clampSidebarWidth(100)).toBe(SIDEBAR_MIN);
    expect(clampSidebarWidth(9999)).toBe(SIDEBAR_MAX);
    expect(clampSidebarWidth(400.4)).toBe(400);
  });

  it('leaves room for the session column on narrow windows', () => {
    expect(clampSidebarWidth(560, 1024)).toBe(544);
    expect(clampSidebarWidth(560, 600)).toBe(SIDEBAR_MIN);
  });

  it('falls back to the default for non-finite input', () => {
    expect(clampSidebarWidth(Number.NaN)).toBe(SIDEBAR_DEFAULT);
  });
});

describe('sidebar width persistence', () => {
  it('has no preference when nothing is stored or the value is junk', () => {
    expect(readSidebarWidth(memoryStore())).toBeNull();
    expect(readSidebarWidth(memoryStore({ [SIDEBAR_WIDTH_KEY]: 'wide' }))).toBeNull();
    expect(readSidebarWidth(null)).toBeNull();
  });

  it('round-trips and clamps stored widths', () => {
    const store = memoryStore();
    writeSidebarWidth(store, 412.7);
    expect(store.data.get(SIDEBAR_WIDTH_KEY)).toBe('413');
    expect(readSidebarWidth(store)).toBe(413);
    expect(readSidebarWidth(memoryStore({ [SIDEBAR_WIDTH_KEY]: '5000' }))).toBe(SIDEBAR_MAX);
  });
});
