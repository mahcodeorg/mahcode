// The app's one push controller (phone apps only).

import { useEffect, useState, useSyncExternalStore } from 'react';
import { borrowApiClient } from '../api/transportFor';
import { platformVault } from '../store/platformVault';
import { browserStore, type ServerConfig } from '../store/servers';
import { PushController } from './controller';
import { pushNative } from './native';
import { parsePushData, type PushTarget } from './tap';

let controller: PushController | null | undefined;

export function pushController(): PushController | null {
  if (controller === undefined) {
    const native = pushNative();
    controller = native
      ? new PushController({ native, store: browserStore(), vault: platformVault(), client: borrowApiClient })
      : null;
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

  useEffect(() => {
    pushNative()?.onTap((data) => {
      const target = parsePushData(data);
      if (target) setTapped(target);
    });
  }, []);

  useEffect(() => {
    if (ready) pushController()?.setServers(servers);
  }, [servers, ready]);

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
    return () => {
      document.removeEventListener('visibilitychange', again);
      window.removeEventListener('online', again);
    };
  }, []);

  useEffect(() => {
    if (!ready || !tapped) return;
    setTapped(null);
    open(tapped);
  }, [ready, tapped, open]);
}
