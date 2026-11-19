// Pairing deep links: `mahcode://pair?...` opens the pairing screen pre-filled
// (relay design §8.4). A link never connects by itself; the user must still
// confirm in the app.
//
// - Android / iOS: the Capacitor App plugin (`appUrlOpen` + launch URL).
// - macOS app: the native side buffers links until the page drains them over
//   the `mahcodeMac` bridge, then pushes later ones as `mahcode:deeplink`
//   window events (detail = URL string).

import { useEffect, useRef } from 'react';
import { isNativePlatform } from '../store/platformVault';
import { macBridge, type MacBridge } from './platform';

/** Window event the macOS app dispatches for each pairing link. */
export const MAC_DEEP_LINK_EVENT = 'mahcode:deeplink';

/** True for URLs the app handles (`mahcode://pair...`). */
export function isPairingUrl(url: string): boolean {
  return /^mahcode:\/\/pair(?:[/?]|$)/i.test(url.trim());
}

/**
 * Listens for pairing links from the macOS app and drains the ones that
 * arrived before the page was ready (cold launch). Returns an unsubscribe.
 */
export function listenMacPairingLinks(
  bridge: MacBridge,
  target: Pick<Window, 'addEventListener' | 'removeEventListener'>,
  onLink: (url: string) => void,
): () => void {
  let disposed = false;
  const deliver = (url: unknown) => {
    if (!disposed && typeof url === 'string' && isPairingUrl(url)) onLink(url);
  };
  const listener = (event: Event) => deliver((event as CustomEvent<unknown>).detail);
  // Listen first, then drain: the native side pushes only after a drain.
  target.addEventListener(MAC_DEEP_LINK_EVENT, listener);
  void bridge.postMessage({ op: 'links.drain' }).then(
    (links) => {
      if (Array.isArray(links)) links.forEach(deliver);
    },
    () => undefined,
  );
  return () => {
    disposed = true;
    target.removeEventListener(MAC_DEEP_LINK_EVENT, listener);
  };
}

function listenCapacitorPairingLinks(onLink: (url: string) => void): () => void {
  let disposed = false;
  let remove: (() => void) | null = null;
  void (async () => {
    const { App } = await import('@capacitor/app');
    const listener = await App.addListener('appUrlOpen', ({ url }) => {
      if (isPairingUrl(url)) onLink(url);
    });
    if (disposed) {
      void listener.remove();
      return;
    }
    remove = () => void listener.remove();
    const launch = await App.getLaunchUrl().catch(() => undefined);
    if (!disposed && launch?.url && isPairingUrl(launch.url)) onLink(launch.url);
  })();
  return () => {
    disposed = true;
    remove?.();
  };
}

/** Calls `onLink` for pairing links the app was launched or resumed with. */
export function usePairingDeepLinks(onLink: (url: string) => void): void {
  const handler = useRef(onLink);
  handler.current = onLink;

  useEffect(() => {
    const call = (url: string) => handler.current(url);
    if (isNativePlatform()) return listenCapacitorPairingLinks(call);
    const bridge = macBridge();
    if (bridge) return listenMacPairingLinks(bridge, window, call);
    return undefined;
  }, []);
}
