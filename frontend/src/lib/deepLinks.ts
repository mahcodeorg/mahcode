// Android deep links: `mahcode://pair?...` opens the pairing screen pre-filled
// (relay design §8.4). A link never connects by itself; the user must still
// confirm in the app.

import { useEffect, useRef } from 'react';
import { isNativePlatform } from '../store/platformVault';

/** True for URLs the app handles (`mahcode://pair...`). */
export function isPairingUrl(url: string): boolean {
  return /^mahcode:\/\/pair(?:[/?]|$)/i.test(url.trim());
}

/** Calls `onLink` for pairing links the app was launched or resumed with. */
export function usePairingDeepLinks(onLink: (url: string) => void): void {
  const handler = useRef(onLink);
  handler.current = onLink;

  useEffect(() => {
    if (!isNativePlatform()) return;
    let disposed = false;
    let remove: (() => void) | null = null;
    void (async () => {
      const { App } = await import('@capacitor/app');
      const listener = await App.addListener('appUrlOpen', ({ url }) => {
        if (isPairingUrl(url)) handler.current(url);
      });
      if (disposed) {
        void listener.remove();
        return;
      }
      remove = () => void listener.remove();
      const launch = await App.getLaunchUrl().catch(() => undefined);
      if (!disposed && launch?.url && isPairingUrl(launch.url)) handler.current(launch.url);
    })();
    return () => {
      disposed = true;
      remove?.();
    };
  }, []);
}
