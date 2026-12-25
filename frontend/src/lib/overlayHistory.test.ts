// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeHistory, settled } from '../testutil/history';
import { openOverlayEntry, replaceHash } from './overlayHistory';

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
