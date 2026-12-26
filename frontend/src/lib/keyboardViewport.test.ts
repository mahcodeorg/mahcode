// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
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

/** Values read in the iOS 18.4 Simulator (iPhone Xs, Safari), docs/coordination/MAILBOX.md #109. */
describe('measured iOS 18.4 keyboard', () => {
  const css = readFileSync('src/index.css', 'utf8');
  const rules = css.slice(css.indexOf(':root[data-keyboard] {'), css.indexOf('.pt-safe {'));

  function page() {
    document.head.innerHTML = `<style>.fixed { position: fixed; } ${rules}</style>`;
    document.body.innerHTML = '<div class="app-shell"></div><div class="kb-dialog fixed"></div>';
  }

  /** Where a box sits on the layout viewport; an in-flow one moves with the document. */
  function placed(selector: string) {
    const style = getComputedStyle(document.querySelector(selector)!);
    const px = (value: string) => Number.parseFloat(value.replace('var(--vv-top)', root.style.getPropertyValue('--vv-top')).replace('var(--vv-height)', root.style.getPropertyValue('--vv-height')));
    const scrolled = style.position === 'fixed' ? 0 : root.scrollTop;
    return { top: px(style.top) - scrolled, height: px(style.height) };
  }

  afterEach(() => {
    root.scrollTop = 0;
    document.head.innerHTML = '';
  });

  it('composer focused: the shell ends where the keyboard begins', () => {
    const vv = fakeViewport(375, 634);
    page();
    start();
    change(vv, { height: 365.66 });
    expect(placed('.app-shell')).toEqual({ top: 0, height: 366 });
    expect(placed('.kb-dialog')).toEqual({ top: 0, height: 366 });
  });

  it('dialog or sidebar input with the document left scrolled, then the composer, then closed', () => {
    const vv = fakeViewport(375, 634);
    page();
    start();
    // #109 gives no visualViewport.height for this case; the composer's is used.
    Object.defineProperty(window, 'innerHeight', { configurable: true, value: 515 });
    root.scrollTop = 97;
    change(vv, { height: 365.66, offsetTop: 96.58 });
    expect(placed('.app-shell')).toEqual({ top: 97, height: 366 });
    expect(placed('.kb-dialog')).toEqual({ top: 97, height: 366 });

    Object.defineProperty(window, 'innerHeight', { configurable: true, value: 634 });
    root.scrollTop = 0;
    change(vv, { offsetTop: 0 }, 'scroll');
    expect(placed('.app-shell')).toEqual({ top: 0, height: 366 });

    change(vv, { height: 634 });
    expect(state()).toBeNull();
  });
});
