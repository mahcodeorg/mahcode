// @vitest-environment happy-dom
// A tapped notification in the whole app: at a cold start, from the background
// and with the app open. The workspace is a stub that, like the real one, shows a
// spinner first and only then listens; it records what it is asked to show.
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
  /** Sessions the daemons no longer have. */
  gone: new Set<string>(),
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
  borrowApiClient: () => ({
    api: {
      getSession: async (id: string) => {
        const { ApiError } = await import('./api/errors');
        if (phone.gone.has(id)) throw new ApiError('404', 404);
        return { id };
      },
    },
    release: () => undefined,
  }),
  releaseTransport: () => undefined,
}));
vi.mock('./components/layout/Workspace', async () => {
  const { useWorkspacePush } = await import('./push/useWorkspacePush');
  const { useEffect, useState } = await import('react');
  function Inner({ serverId }: { serverId: string }) {
    useWorkspacePush(serverId, null, true, async (id) => {
      phone.opened.push(`${serverId}:${id}`);
      return true;
    });
    return <div data-server={serverId} />;
  }
  return {
    Workspace: ({ server }: { server: { id: string } }) => {
      const [socket, setSocket] = useState(false);
      useEffect(() => {
        const timer = setTimeout(() => setSocket(true), 5);
        return () => clearTimeout(timer);
      }, []);
      return socket ? <Inner serverId={server.id} /> : <p>spinner</p>;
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
  phone.gone = new Set();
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
  it('at a cold start is kept until the workspace of its server is there', async () => {
    await act(async () => phone.tap(payload('b')));
    expect(shown()).toBeUndefined();
    await load();
    expect(shown()).toBe('b');
    expect(phone.opened).toEqual([`b:${SESSION}`]);
  });

  it('at a cold start on the selected server is kept too', async () => {
    await act(async () => phone.tap(payload('a')));
    await load();
    expect(phone.opened).toEqual([`a:${SESSION}`]);
  });

  it('from the background switches to the other server', async () => {
    await load();
    expect(shown()).toBe('a');
    await act(async () => phone.tap(payload('b')));
    await settle();
    expect(shown()).toBe('b');
    expect(phone.opened).toEqual([`b:${SESSION}`]);
  });

  it('with the app open asks the workspace of the same server', async () => {
    await load();
    await act(async () => phone.tap(payload('a')));
    await settle();
    expect(phone.opened).toEqual([`a:${SESSION}`]);
    expect(shown()).toBe('a');
  });

  it.each([
    ['an unknown machine', payload('zz')],
    ['a test push', { session_id: '', machine_id: 'machine-b', kind: 'test' }],
    ['the nil session', { ...payload('b'), session_id: '00000000-0000-0000-0000-000000000000' }],
  ])('for %s leaves the app as it is', async (_name, data) => {
    await load();
    await act(async () => phone.tap(data));
    await settle();
    expect(shown()).toBe('a');
    expect(phone.opened).toEqual([]);
    expect(remembered('b')).toBeNull();
  });

  it('for a deleted session of another server stays, with the last session untouched', async () => {
    const last = 'aaaaaaaa-9c4d-4f7a-8a11-1d2e3f4a5b6c';
    window.localStorage.setItem('mahcode.lastSession.v1.b', last);
    phone.gone.add(SESSION);
    await load();
    await act(async () => phone.tap(payload('b')));
    await settle();
    expect(shown()).toBe('a');
    expect(phone.opened).toEqual([]);
    expect(remembered('b')).toBe(last);
  });
});
