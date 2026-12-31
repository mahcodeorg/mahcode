// @vitest-environment happy-dom
// A tapped notification in the whole app: at a cold start, from the background
// and with the app open. The workspace is a stub that records what it is asked.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import { relayServer } from './push/fake.testutil';
import { memoryStore } from './store/servers';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

const phone = vi.hoisted(() => ({
  tap: (_data: unknown): void => undefined,
  opened: [] as string[],
  release: (): void => undefined,
}));

vi.mock('./push/native', () => ({
  pushNative: () => ({
    platform: 'apns',
    info: async () => ({ configured: true, environment: 'sandbox', appId: 'app' }),
    permission: async () => 'prompt',
    onToken: () => undefined,
    onTokenError: () => undefined,
    onTap: (listener: (data: unknown) => void) => {
      phone.tap = listener;
    },
    setOpenSession: async () => undefined,
  }),
}));
vi.mock('./store/serverRepo', () => ({
  createServerRepo: () => ({
    // Held back until the test lets it go: a tap can come first.
    loadAll: () =>
      new Promise((resolve) => {
        phone.release = () => resolve([relayServer('a'), relayServer('b')]);
      }),
    persist: async () => true,
    forget: async () => undefined,
  }),
}));
vi.mock('./api/transportFor', () => ({
  apiClientFor: () => ({ health: async () => ({ version: '1' }) }),
  borrowApiClient: () => ({ api: {}, release: () => undefined }),
  releaseTransport: () => undefined,
}));
vi.mock('./components/layout/Workspace', async () => {
  const { useWorkspacePush } = await import('./push/useWorkspacePush');
  return {
    Workspace: ({ server }: { server: { id: string } }) => {
      useWorkspacePush(null, (id) => phone.opened.push(id));
      return <div data-server={server.id} />;
    },
  };
});

const SESSION = '0b2f6a1e-9c4d-4f7a-8a11-1d2e3f4a5b6c';
const payload = (machine: string) => ({ session_id: SESSION, machine_id: `machine-${machine}`, kind: 'needs_input' });
const shown = () => document.querySelector<HTMLElement>('[data-server]')?.dataset.server;
const remembered = (server: string) => window.localStorage.getItem(`mahcode.lastSession.v1.${server}`);
const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));

let root: Root | null = null;

beforeEach(async () => {
  // Node's own global `localStorage` hides the DOM one.
  Object.defineProperty(window, 'localStorage', { configurable: true, value: memoryStore() });
  window.localStorage.setItem('mahcode.selectedServer.v1', 'a');
  phone.opened = [];
  const container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
  await act(async () => root!.render(<App />));
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
});

async function load() {
  await act(async () => phone.release());
  await settle();
}

describe('a tapped notification', () => {
  it('at a cold start waits for the servers, then opens its server and session', async () => {
    await act(async () => phone.tap(payload('b')));
    expect(shown()).toBeUndefined();
    await load();
    expect(shown()).toBe('b');
    expect(remembered('b')).toBe(SESSION);
  });

  it('from the background switches to the other server', async () => {
    await load();
    expect(shown()).toBe('a');
    await act(async () => phone.tap(payload('b')));
    await settle();
    expect(shown()).toBe('b');
    expect(remembered('b')).toBe(SESSION);
  });

  it('with the app open asks the workspace of the same server', async () => {
    await load();
    await act(async () => phone.tap(payload('a')));
    expect(phone.opened).toEqual([SESSION]);
    expect(shown()).toBe('a');
  });

  it('from an unknown machine leaves the app as it is', async () => {
    await load();
    await act(async () => phone.tap(payload('zz')));
    expect(shown()).toBe('a');
    expect(phone.opened).toEqual([]);
    expect(remembered('a')).toBeNull();
  });
});
