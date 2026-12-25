// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeHistory, settled } from '../testutil/history';
import { dismissTopDialog, openOverlayEntry, replaceHash } from './overlayHistory';

let history: ReturnType<typeof fakeHistory>;
let heard: string[];
const hear = () => heard.push(window.location.hash);

beforeEach(() => {
  history = fakeHistory();
  replaceHash('#/s/old');
  heard = [];
  window.addEventListener('hashchange', hear);
});

afterEach(async () => {
  await settled();
  window.removeEventListener('hashchange', hear);
  vi.restoreAllMocks();
});

describe('the sidebar history entry', () => {
  it('is closed by back without changing the page', async () => {
    const onBack = vi.fn();
    const release = openOverlayEntry(onBack);
    expect(history.depth()).toBe(2);
    history.back();
    await settled();
    expect(onBack).toHaveBeenCalledOnce();
    release();
    await settled();
    expect(history.hashes()).toEqual(['#/s/old']);
  });

  it('is removed on release', async () => {
    const onBack = vi.fn();
    openOverlayEntry(onBack)();
    await settled();
    expect(history.hashes()).toEqual(['#/s/old']);
    expect(onBack).not.toHaveBeenCalled();
  });

  it.each([
    ['before', true],
    ['after', false],
  ])('keeps a navigation made %s the release, unheard by the page', async (_, before) => {
    const release = openOverlayEntry(() => undefined);
    if (before) replaceHash('#/s/new');
    release();
    if (!before) replaceHash('#/s/new');
    await settled();
    expect(history.hashes()).toEqual(['#/s/new']);
    expect(heard).toEqual([]);
  });

  it('can be opened again while the last one is still going away', async () => {
    openOverlayEntry(() => undefined)();
    const onBack = vi.fn();
    openOverlayEntry(onBack);
    await settled();
    expect(history.depth()).toBe(2);
    history.back();
    await settled();
    expect(onBack).toHaveBeenCalledOnce();
  });
});

describe('back from a session to its bot', () => {
  const toBot = () => replaceHash('#/s/bot');

  beforeEach(() => replaceHash('#/s/child'));

  it('goes to the bot once, leaving nothing to come back to', async () => {
    replaceHash('#/s/bot');
    const release = openOverlayEntry(toBot, { navigation: true });
    replaceHash('#/s/child');
    history.back();
    await settled();
    release();
    await settled();
    expect(history.hashes()).toEqual(['#/s/bot']);
    expect(heard).toEqual([]);
  });

  it('keeps one entry while moving between sessions', async () => {
    openOverlayEntry(toBot, { navigation: true })();
    const release = openOverlayEntry(toBot, { navigation: true });
    replaceHash('#/s/other');
    await settled();
    expect(history.depth()).toBe(2);
    release();
    await settled();
    expect(history.hashes()).toEqual(['#/s/other']);
  });

  it('closes an overlay first, even one registered earlier', async () => {
    const onClose = vi.fn();
    const onBot = vi.fn();
    openOverlayEntry(onClose);
    const release = openOverlayEntry(onBot, { navigation: true });
    history.back();
    await settled();
    expect(onClose).toHaveBeenCalledOnce();
    expect(onBot).not.toHaveBeenCalled();
    expect(history.depth()).toBe(2);
    release();
    await settled();
    expect(history.depth()).toBe(1);
  });

  it('stays registered while back closes a dialog', async () => {
    const dialog = document.body.appendChild(document.createElement('div'));
    dialog.setAttribute('role', 'dialog');
    dialog.addEventListener('keydown', (e) => e.key === 'Escape' && dialog.remove());
    const onBot = vi.fn();
    const release = openOverlayEntry(() => (dismissTopDialog() ? true : onBot()), { navigation: true });
    history.back();
    await settled();
    expect(dialog.isConnected).toBe(false);
    expect(onBot).not.toHaveBeenCalled();
    history.back();
    await settled();
    expect(onBot).toHaveBeenCalledOnce();
    release();
  });

  it('reuses the entry a reload left behind', async () => {
    window.history.pushState({ mahcodeDrawer: true }, '');
    const release = openOverlayEntry(toBot, { navigation: true });
    expect(history.depth()).toBe(2);
    release();
    await settled();
    expect(history.depth()).toBe(1);
  });
});
