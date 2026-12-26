// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { installKeyboardViewport } from './keyboardViewport';

/** A phone screen whose visual viewport the test moves around. */
function fakeViewport(width: number, height: number) {
  const vv = Object.assign(new EventTarget(), { width, height, offsetTop: 0, offsetLeft: 0, scale: 1 });
  Object.defineProperty(window, 'visualViewport', { configurable: true, value: vv });
  setLayoutHeight(height);
  return vv;
}

function setLayoutHeight(height: number) {
  Object.defineProperty(window, 'innerHeight', { configurable: true, value: height });
  Object.defineProperty(document.documentElement, 'clientHeight', { configurable: true, value: height });
}

function pointer(coarse: boolean) {
  vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: coarse } as MediaQueryList);
}

const root = document.documentElement;
const state = () =>
  root.hasAttribute('data-keyboard')
    ? { top: root.style.getPropertyValue('--vv-top'), height: root.style.getPropertyValue('--vv-height') }
    : null;

let stop: (() => void) | null = null;

function change(vv: EventTarget, values: Record<string, number>, event = 'resize') {
  Object.assign(vv, values);
  vv.dispatchEvent(new Event(event));
  vi.advanceTimersByTime(50);
}

function start() {
  stop = installKeyboardViewport();
  vi.advanceTimersByTime(50);
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'cancelAnimationFrame'] });
  pointer(true);
});

afterEach(() => {
  stop?.();
  stop = null;
  vi.useRealTimers();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

describe('installKeyboardViewport', () => {
  it('publishes the visible area while an iOS keyboard is open and clears it on close', () => {
    const vv = fakeViewport(390, 844);
    start();
    expect(state()).toBeNull();
    change(vv, { height: 460 });
    expect(state()).toEqual({ top: '0px', height: '460px' });
    change(vv, { height: 416 }); // taller keyboard: another language, suggestions
    expect(state()).toEqual({ top: '0px', height: '416px' });
    change(vv, { height: 844 });
    expect(state()).toBeNull();
    expect(root.style.getPropertyValue('--vv-height')).toBe('');
  });

  it('follows a visual viewport that iOS has panned down', () => {
    const vv = fakeViewport(390, 844);
    start();
    change(vv, { height: 460 });
    change(vv, { offsetTop: 120 }, 'scroll');
    expect(state()).toEqual({ top: '120px', height: '460px' });
  });

  it('does not take pinch zoom for a keyboard', () => {
    const vv = fakeViewport(390, 844);
    start();
    change(vv, { width: 195, height: 422, scale: 2, offsetTop: 200 });
    expect(state()).toBeNull();
  });

  it('keeps the keyboard-sized layout, unpanned, when zoomed with the keyboard up', () => {
    const vv = fakeViewport(390, 844);
    start();
    change(vv, { height: 460 });
    change(vv, { width: 195, height: 230, scale: 2, offsetTop: 90 });
    expect(state()).toEqual({ top: '0px', height: '460px' });
  });

  it('survives rotation with the keyboard open', () => {
    const vv = fakeViewport(390, 844);
    start();
    change(vv, { height: 460 });
    setLayoutHeight(390);
    change(vv, { width: 844, height: 190 });
    expect(state()).toEqual({ top: '0px', height: '190px' });
    change(vv, { height: 390 });
    expect(state()).toBeNull();
  });

  it('gives Android, which resizes the whole WebView, the same height it already has', () => {
    const vv = fakeViewport(390, 800);
    start();
    setLayoutHeight(480);
    change(vv, { height: 480 });
    // An absolute height, so the keyboard is not subtracted a second time.
    expect(state()).toEqual({ top: '0px', height: '480px' });
  });

  it('changes nothing on desktop', () => {
    pointer(false);
    const vv = fakeViewport(1440, 900);
    start();
    change(vv, { height: 400 });
    expect(state()).toBeNull();
  });

  it('does nothing without visualViewport', () => {
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: undefined });
    start();
    expect(state()).toBeNull();
  });

  it('scrolls the focused field into view when the space changes, not on every pan', () => {
    const vv = fakeViewport(390, 844);
    document.body.innerHTML = '<textarea></textarea>';
    const field = document.querySelector('textarea')!;
    const reveal = vi.fn();
    field.scrollIntoView = reveal;
    field.focus();
    start();
    change(vv, { height: 460 });
    change(vv, { offsetTop: 40 }, 'scroll');
    expect(reveal).toHaveBeenCalledTimes(1);
    expect(reveal).toHaveBeenCalledWith({ block: 'nearest' });
  });

  it('clears the variables when uninstalled', () => {
    const vv = fakeViewport(390, 844);
    start();
    change(vv, { height: 460 });
    stop?.();
    expect(state()).toBeNull();
  });
});
