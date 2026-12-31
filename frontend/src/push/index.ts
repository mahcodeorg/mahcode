// The app's one push controller (phone and Mac apps).

import { useEffect, useState, useSyncExternalStore } from 'react';
import { borrowApiClient } from '../api/transportFor';
import { macBridge } from '../lib/platform';
import { platformVault } from '../store/platformVault';
import { browserStore, type ServerConfig } from '../store/servers';
import { usePushAvailable } from './availability';
import { PushController } from './controller';
import { pushNative } from './native';
import { parsePushData, type PushTarget } from './tap';

let controller: PushController | null = null;

export function pushController(): PushController | null {
  const native = controller ? null : pushNative();
  if (native) {
    controller = new PushController({ native, store: browserStore(), vault: platformVault(), client: borrowApiClient });
  }
  return controller;
}

/** Re-renders when the controller's state changes. */
export function usePushState(source: PushController): number {
  return useSyncExternalStore(source.subscribe, source.getVersion, source.getVersion);
}

/**
 * Registers the loaded servers and hands out tapped notifications once the app
 * is ready for them: a tap that started the app waits here until then.
 */
export function usePush(servers: ServerConfig[], ready: boolean, open: (target: PushTarget) => void): void {
  const [tapped, setTapped] = useState<PushTarget | null>(null);
  const available = usePushAvailable();

  useEffect(() => {
    pushNative()?.onTap((data) => {
      const target = parsePushData(data);
      if (target) setTapped(target);
    });
  }, [available]);

  useEffect(() => {
    if (ready) pushController()?.setServers(servers);
  }, [servers, ready, available]);

  useEffect(() => {
    const push = pushController();
    if (!push) return;
    // Back in front or back online: try what failed, and see a changed permission.
    const again = () => {
      if (document.visibilityState === 'hidden') return;
      void push.refresh().then(() => push.sync());
    };
    document.addEventListener('visibilitychange', again);
    window.addEventListener('online', again);
    // A Mac window stays visible while the person is in the system settings.
    const mac = macBridge() !== null;
    if (mac) window.addEventListener('focus', again);
    return () => {
      document.removeEventListener('visibilitychange', again);
      window.removeEventListener('online', again);
      if (mac) window.removeEventListener('focus', again);
    };
  }, [available]);

  useEffect(() => {
    if (!ready || !tapped) return;
    setTapped(null);
    open(tapped);
  }, [ready, tapped, open]);
}
