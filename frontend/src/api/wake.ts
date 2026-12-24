// One "the app is back" signal for everything that holds a connection. The
// page's `visibilitychange` / `pageshow` / `online` and Capacitor's
// `appStateChange` often fire together, so they are merged here: listeners get
// one call per wake (plus one more if the network only returns afterwards).

import { isNativePlatform } from '../store/platformVault';

export interface Wake {
  /** Whether an open-looking connection should be assumed dead. */
  replace: boolean;
}

/** A phone away this long has most likely lost its sockets. */
export const REPLACE_AFTER_AWAY_MS = 20_000;
/** Events closer together than this are one wake. */
export const WAKE_COALESCE_MS = 1_000;
/** After a wake, attempts are short and retried quickly for this long. */
export const WAKE_WINDOW_MS = 15_000;
/** Pause before the n-th quick retry (the last one repeats). */
export const WAKE_RETRY_MS = [300, 600, 1_000, 2_000];

const listeners = new Set<(wake: Wake) => void>();
let hiddenAt: number | null = null;
let lastAt = -Infinity;
let lastReplaced = false;
let uninstall: (() => void) | null = null;

export function quickRetryDelay(retry: number): number {
  const base = WAKE_RETRY_MS[Math.min(retry, WAKE_RETRY_MS.length - 1)]!;
  // Jitter, so many clients waking together do not arrive in step.
  return base * (0.75 + Math.random() * 0.5);
}

/** Desktop tabs and windows keep their sockets while hidden; phones do not. */
function suspendsInBackground(): boolean {
  return isNativePlatform() || Boolean(globalThis.matchMedia?.('(pointer: coarse)').matches);
}

function left(): void {
  hiddenAt ??= Date.now();
}

/** `lost`: the page was frozen or the network went away, however long ago. */
function woke(lost = false): void {
  const now = Date.now();
  const awayMs = hiddenAt === null ? 0 : now - hiddenAt;
  hiddenAt = null;
  const replace = lost || (awayMs >= REPLACE_AFTER_AWAY_MS && suspendsInBackground());
  // A repeat only counts when it says more than the first one did.
  if (now - lastAt < WAKE_COALESCE_MS && (lastReplaced || !replace)) return;
  lastAt = now;
  lastReplaced = replace;
  for (const listener of [...listeners]) listener({ replace });
}

function install(): () => void {
  if (typeof document === 'undefined' || typeof window === 'undefined') return () => {};
  const onVisibility = () => (document.visibilityState === 'visible' ? woke() : left());
  // Back/forward cache restore: the page was frozen without a visibility change.
  const onPageShow = (event: PageTransitionEvent) => {
    if (event.persisted) woke(true);
  };
  const onOnline = () => {
    if (document.visibilityState !== 'hidden') woke(true);
  };
  document.addEventListener('visibilitychange', onVisibility);
  window.addEventListener('pagehide', left);
  window.addEventListener('pageshow', onPageShow);
  window.addEventListener('online', onOnline);

  let removed = false;
  let removeNative: (() => void) | null = null;
  if (isNativePlatform()) {
    void import('@capacitor/app').then(async ({ App }) => {
      const handle = await App.addListener('appStateChange', ({ isActive }) => (isActive ? woke() : left()));
      if (removed) void handle.remove();
      else removeNative = () => void handle.remove();
    });
  }
  return () => {
    removed = true;
    removeNative?.();
    document.removeEventListener('visibilitychange', onVisibility);
    window.removeEventListener('pagehide', left);
    window.removeEventListener('pageshow', onPageShow);
    window.removeEventListener('online', onOnline);
  };
}

/** Calls `listener` once per wake; returns an unsubscribe. */
export function onWake(listener: (wake: Wake) => void): () => void {
  listeners.add(listener);
  uninstall ??= install();
  return () => {
    listeners.delete(listener);
    if (listeners.size > 0) return;
    uninstall?.();
    uninstall = null;
  };
}

/** Test helper: forget the last wake. */
export function resetWake(): void {
  hiddenAt = null;
  lastAt = -Infinity;
  lastReplaced = false;
}
