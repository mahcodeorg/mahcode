// @vitest-environment happy-dom
// The real path to Settings: the whole workspace shell with a daemon that never
// answers, so only the shell itself is on screen.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../settings/SettingsDialog'; // lazy in the app: loaded up front here
import { pendingOpenSession, requestOpenSession } from '../../push/tap';
import { memoryStore } from '../../store/servers';
import { fakeHistory, settled } from '../../testutil/history';
import { swipe, touch } from '../../testutil/touch';
import { Workspace } from './Workspace';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

class SilentSocket {
  static CONNECTING = 0;
  static OPEN = 1;
  readyState = 0;
  send() {}
  close() {}
  addEventListener() {}
  removeEventListener() {}
}

let root: Root | null = null;
let desktop = false;

beforeEach(() => {
  vi.stubGlobal('fetch', () => new Promise<never>(() => undefined));
  vi.stubGlobal('WebSocket', SilentSocket);
  window.matchMedia = ((query: string) => ({
    matches: desktop && query.includes('min-width'),
    media: query,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
  window.history.replaceState(null, '', '#/');
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function mount() {
  const container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
  act(() =>
    root!.render(
      <Workspace
        server={{ id: 's', name: 'Local', baseUrl: 'http://127.0.0.1:1' }}
        version="0.0.0"
        onSwitchServer={() => undefined}
        onUpdateServer={() => undefined}
      />,
    ),
  );
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector);
/** Also lets a lazily loaded dialog resolve. */
const click = (node: HTMLElement | null) =>
  act(async () => {
    node!.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
const section = () => q('[role="dialog"][aria-label="Settings"] [data-settings-scroll]')?.dataset.section;

describe('opening Settings', () => {
  it('gives way to the session of a tapped notification', async () => {
    const id = '0b2f6a1e-9c4d-4f7a-8a11-1d2e3f4a5b6c';
    const session = { id, title: 'Tapped', project_id: 'p', status: 'idle', workspace_id: null };
    vi.stubGlobal('fetch', (url: string) =>
      url.endsWith(`/api/sessions/${id}`)
        ? Promise.resolve(new Response(JSON.stringify(session)))
        : new Promise<never>(() => undefined),
    );
    desktop = false;
    mount();
    await click(q('[aria-label="Open menu"]') ?? q('[aria-label="Open sidebar"]'));
    await click(q('button[aria-label="Settings"]'));
    expect(section()).toBe('general');
    await act(async () => {
      requestOpenSession('s', id);
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(section()).toBeUndefined();
    expect(window.location.hash).toBe(`#/s/${id}`);
  });

  it('opens a session tapped before the workspace was there, and remembers only a found one', async () => {
    const found = '1b2f6a1e-9c4d-4f7a-8a11-1d2e3f4a5b6c';
    const gone = '2b2f6a1e-9c4d-4f7a-8a11-1d2e3f4a5b6c';
    const storage = memoryStore();
    vi.stubGlobal('localStorage', storage);
    Object.defineProperty(window, 'localStorage', { configurable: true, value: storage });
    vi.stubGlobal('fetch', (url: string) => {
      if (url.endsWith(`/api/sessions/${found}`)) {
        return Promise.resolve(new Response(JSON.stringify({ id: found, project_id: 'p', status: 'idle' })));
      }
      if (url.endsWith(`/api/sessions/${gone}`)) return Promise.resolve(new Response('{}', { status: 404 }));
      return new Promise<never>(() => undefined);
    });
    const remembered = () => storage.getItem('mahcode.lastSession.v1.s');
    const wait = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));

    requestOpenSession('s', found);
    mount();
    await wait();
    expect(window.location.hash).toBe(`#/s/${found}`);
    expect(remembered()).toBe(found);

    await act(async () => requestOpenSession('s', gone));
    await wait();
    expect(window.location.hash).toBe(`#/s/${found}`);
    expect(remembered()).toBe(found);
    expect(pendingOpenSession('s')).toBeNull();
  });

  it('shows General from the phone sidebar', async () => {
    desktop = false;
    mount();
    await click(q('[aria-label="Open menu"]') ?? q('[aria-label="Open sidebar"]'));
    await click(q('button[aria-label="Settings"]'));
    expect(section()).toBe('general');
    expect(document.body.textContent).toContain('Send message');
  });

  it('shows General from the desktop left rail', async () => {
    desktop = true;
    mount();
    await click(q('button[aria-label="Settings"]'));
    expect(section()).toBe('general');
  });
});

describe('navigating from the phone sidebar', () => {
  const sidebar = () => q('aside[class*="w-[92vw]"]')!;
  const isOpen = () => !sidebar().hasAttribute('inert');
  const button = (label: string) =>
    [...sidebar().querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent)?.includes(label)) ?? null;
  const wait = () => act(settled);
  /** A real tap starts with a touch, which ends the after-swipe click guard. */
  const tap = async (node: HTMLElement | null) => {
    touch(node!, 'touchstart', 100, 100);
    touch(node!, 'touchend', 100, 100);
    await click(node);
  };

  async function openSidebar() {
    desktop = false;
    const history = fakeHistory();
    mount();
    swipe(q('main')!, [40, 300], [320, 300]);
    await wait();
    expect(isOpen()).toBe(true);
    expect(history.depth()).toBe(2);
    return history;
  }

  it('closes on back without leaving the page', async () => {
    const history = await openSidebar();
    history.back();
    await wait();
    expect(isOpen()).toBe(false);
    expect(history.depth()).toBe(1);
  });

  it('lands on Settings with no entry left over', async () => {
    const history = await openSidebar();
    await tap(button('Settings'));
    await wait();
    expect(isOpen()).toBe(false);
    expect(section()).toBe('general');
    expect(history.hashes()).toEqual(['#/settings/general']);
  });

  it('lands on Automations with no entry left over', async () => {
    const history = await openSidebar();
    await tap(button('Automations'));
    await wait();
    expect(isOpen()).toBe(false);
    expect(history.hashes()).toEqual(['#/automations']);
    expect(window.location.hash).toBe('#/automations');
  });
});
