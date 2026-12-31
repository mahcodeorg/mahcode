// @vitest-environment happy-dom
// Notifications in the Mac app's page, against a stand-in shell.

import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { NotificationsSection, testMessage } from '../components/settings/sections/NotificationsSection';
import type { ApiClient } from '../api/http';
import { MAC_BRIDGE_NAME } from '../lib/platform';
import type { ServerConfig } from '../store/servers';
import { resetPushAvailability, usePushAvailable } from './availability';
import { PushController } from './controller';
import { usePush } from './index';
import { fakeMacShell } from './fakeMac.testutil';
import { pushWorld, relayServer } from './fake.testutil';
import { detectMacPush, MAC_PUSH_TAP_EVENT } from './macNative';
import { pushNative, setMacPush } from './native';
import { serverForMachine, type PushTarget } from './tap';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

type Shell = ReturnType<typeof fakeMacShell>;
let root: Root | null = null;

const settle = () => act(async () => new Promise((resolve) => setTimeout(resolve, 10)));

async function mount(node: ReactNode): Promise<HTMLElement> {
  const host = document.createElement('div');
  root = createRoot(host);
  await act(async () => root!.render(node));
  await settle();
  return host;
}

function Probe({ seen }: { seen: (available: boolean) => void }) {
  seen(usePushAvailable());
  return null;
}

function Taps({ ready, open }: { ready: boolean; open: (target: PushTarget) => void }) {
  usePush([], ready, open);
  return null;
}

/** Puts the stand-in where the app's bridge is, and its events on `window`. */
function inMacApp(options?: Parameters<typeof fakeMacShell>[0]): Shell {
  const shell = fakeMacShell(options);
  (window as unknown as { webkit: unknown }).webkit = { messageHandlers: { [MAC_BRIDGE_NAME]: shell.bridge } };
  return shell;
}

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  delete (window as unknown as { webkit?: unknown }).webkit;
  setMacPush(null);
  resetPushAvailability();
});

describe('notifications in the Mac app', () => {
  it('stay hidden with an older app shell', async () => {
    const shell = inMacApp({ old: true });
    const seen = vi.fn();
    await mount(<Probe seen={seen} />);
    expect(shell.ops()).toEqual(['push.info']);
    expect(seen).toHaveBeenLastCalledWith(false);
    expect(pushNative()).toBeNull();
  });

  it('stay hidden in a browser', async () => {
    const seen = vi.fn();
    await mount(<Probe seen={seen} />);
    expect(seen).toHaveBeenLastCalledWith(false);
  });

  it('open the session of the tap that started the app, once the app is ready', async () => {
    const tap = { session_id: '0b9e2a52-6a77-4f7e-9a57-2f7f0c1d9a11', kind: 'needs_input', machine_id: 'machine-a' };
    inMacApp({ early: { taps: [tap] } });
    const open = vi.fn();
    await mount(<Taps ready={false} open={open} />);
    expect(open).not.toHaveBeenCalled();
    await act(async () => root!.render(<Taps ready open={open} />));
    await settle();
    expect(open).toHaveBeenCalledExactlyOnceWith({ sessionId: tap.session_id, machineId: 'machine-a' });
    window.dispatchEvent(new CustomEvent(MAC_PUSH_TAP_EVENT, { detail: { ...tap, kind: 'test', session_id: '' } }));
    await settle();
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('register with the daemon on this Mac and with one behind the relay', async () => {
    const shell = fakeMacShell();
    const world = pushWorld();
    // The daemon on the same Mac: added by address, without a token.
    const local: ServerConfig = { id: 'a', name: 'Local', baseUrl: 'http://127.0.0.1:4040' };
    world.daemons.a!.machineId = 'machine-here';
    const controller = new PushController({
      native: (await detectMacPush(shell.bridge, shell.target))!,
      store: world.store,
      vault: world.vault,
      client: (server) => ({
        api: {
          workspaceClient: () => ({
            request: (method: string, path: string, body?: unknown) => world.daemons[server.id]!.request(method, path, body),
          }),
        } as unknown as ApiClient,
        release: () => undefined,
      }),
    });
    controller.setServers([local, world.b]);
    await controller.enable('a');
    await controller.enable('b');
    await controller.sync();
    for (const id of ['a', 'b']) {
      expect([...world.daemons[id]!.rows.values()]).toMatchObject([
        { platform: 'apns', token: 'mac-token', environment: 'production', app_id: 'dev.mahcode.app', device_name: 'Test Mac' },
      ]);
    }
    expect(serverForMachine([local, world.b], 'machine-here', controller.machineIds())?.id).toBe('a');
    controller.dispose();
  });

  it('say "this phone" without the bridge', () => {
    expect(testMessage({ status: 'invalid_token' }).text).toContain('This phone’s address');
  });

  it('say "this Mac", and never ask by themselves', async () => {
    const shell = inMacApp();
    const host = await mount(<NotificationsSection server={relayServer('a')} />);
    expect(host.textContent).toContain('Alerts on this Mac when a session on a');
    expect(host.textContent).toContain('Send alerts from a to this Mac.');
    expect(host.textContent).not.toContain('this phone');
    expect(shell.ops()).not.toContain('push.requestPermission');
    expect(shell.ops()).not.toContain('push.register');
    expect(testMessage({ status: 'invalid_token' }).text).toContain('This Mac’s address');
  });
});
