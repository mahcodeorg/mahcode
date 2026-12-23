// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { SIDEBAR_DEFAULT, SIDEBAR_WIDTH_KEY, SidebarResizer, useSidebarWidth } from './SidebarResizer';

function Harness() {
  const { width, setWidth } = useSidebarWidth();
  return <SidebarResizer width={width} onResize={setWidth} />;
}

let root: Root;
let host: HTMLDivElement;

const mount = () => {
  host = document.createElement('div');
  root = createRoot(host);
  act(() => root.render(<Harness />));
};
const reload = () => {
  act(() => root.unmount());
  mount();
};
const handle = () => host.querySelector<HTMLElement>('[role="separator"]')!;
const shown = () => Number(handle().getAttribute('aria-valuenow'));
const saved = () => window.localStorage.getItem(SIDEBAR_WIDTH_KEY);
const resizeWindow = (width: number) =>
  act(() => {
    Object.defineProperty(window, 'innerWidth', { value: width, configurable: true });
    window.dispatchEvent(new Event('resize'));
  });
const press = (key: string) => act(() => void handle().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })));
const pointer = (type: string, clientX: number) =>
  act(() => void handle().dispatchEvent(new PointerEvent(type, { clientX, button: 0, pointerId: 1, bubbles: true })));
const drag = (dx: number) => {
  pointer('pointerdown', 0);
  if (dx !== 0) pointer('pointermove', dx);
  pointer('pointerup', dx);
};

beforeEach(() => {
  const data = new Map<string, string>();
  const store = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
  Object.defineProperty(window, 'localStorage', { value: store, configurable: true });
  resizeWindow(1920);
});
afterEach(() => act(() => root.unmount()));

describe('useSidebarWidth', () => {
  it('starts at the default without saving it', () => {
    mount();
    expect(shown()).toBe(SIDEBAR_DEFAULT);
    drag(0);
    expect(saved()).toBeNull();
  });

  it('keeps a saved width over the default', () => {
    window.localStorage.setItem(SIDEBAR_WIDTH_KEY, '300');
    mount();
    expect(shown()).toBe(300);
  });

  it('survives a reload after dragging and after keyboard resizing', () => {
    mount();
    drag(60);
    reload();
    expect(shown()).toBe(SIDEBAR_DEFAULT + 60);
    press('ArrowLeft');
    reload();
    expect(shown()).toBe(SIDEBAR_DEFAULT + 44);
  });

  it('gives the preferred width back after the window shrinks and grows', () => {
    window.localStorage.setItem(SIDEBAR_WIDTH_KEY, '520');
    mount();
    resizeWindow(900);
    expect(shown()).toBe(420);
    // Neither a click nor a push against the limit is a new preference.
    drag(0);
    press('ArrowRight');
    drag(80);
    expect(saved()).toBe('520');
    resizeWindow(1920);
    expect(shown()).toBe(520);
  });

  it('saves a real resize made in a narrow window', () => {
    window.localStorage.setItem(SIDEBAR_WIDTH_KEY, '520');
    mount();
    resizeWindow(900);
    press('ArrowLeft');
    resizeWindow(1920);
    expect(shown()).toBe(404);
    expect(saved()).toBe('404');
  });

  it.each([
    ['Home', () => press('Home')],
    ['double-click', () => act(() => void handle().dispatchEvent(new MouseEvent('dblclick', { bubbles: true })))],
  ])('%s resets to the default and forgets the saved width', (_name, reset) => {
    window.localStorage.setItem(SIDEBAR_WIDTH_KEY, '300');
    mount();
    reset();
    expect(shown()).toBe(SIDEBAR_DEFAULT);
    expect(saved()).toBeNull();
  });
});
