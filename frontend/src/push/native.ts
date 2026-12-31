// The device side of notifications. On a phone: the Capacitor push plugin plus
// the app's own `PushSupport` plugin (`ios/App/App/PushSupport.swift`,
// `android/.../PushSupportPlugin.java`). In the Mac app: `macNative.ts`. Tests
// use a fake of `PushNative`.

import { Capacitor, registerPlugin } from '@capacitor/core';
import { isCapacitorNative } from '../lib/platform';

export interface PushSupportInfo {
  /** False when this build cannot receive push (no Firebase, no entitlement). */
  configured: boolean;
  environment: 'sandbox' | 'production';
  appId: string;
  deviceName?: string;
}

/** `ask_again`: refused once on Android, which still asks a second time. */
export type PushPermission = 'granted' | 'denied' | 'prompt' | 'ask_again';

export interface PushNative {
  platform: 'apns' | 'fcm';
  info(): Promise<PushSupportInfo>;
  permission(): Promise<PushPermission>;
  requestPermission(): Promise<PushPermission>;
  /** Asks for the device token; it arrives through `onToken`. Never call when not configured. */
  register(): Promise<void>;
  /** Drops the token and stops Android making new ones. Never call when not configured. */
  unregister(): Promise<void>;
  onToken(listener: (token: string) => void): void;
  onTokenError(listener: (message: string) => void): void;
  /** A notification was tapped, including the one the app was started by. */
  onTap(listener: (data: unknown) => void): void;
  /** The session on screen: its notifications show no banner. */
  setOpenSession(sessionId: string | null): Promise<void>;
}

interface PushSupportPlugin {
  info(): Promise<PushSupportInfo>;
  setOpenSession(options: { sessionId: string | null }): Promise<void>;
}

const PushSupport = registerPlugin<PushSupportPlugin>('PushSupport');

/** Android says `prompt-with-rationale` once the person has refused: it can be asked again. */
export const toPermission = (state: string): PushPermission => {
  if (state === 'prompt-with-rationale') return 'ask_again';
  return state === 'granted' || state === 'prompt' ? state : 'denied';
};

function capacitorPush(): PushNative {
  // Loaded on demand so the web and Mac builds never touch the plugin. The
  // module is returned, not the plugin proxy, which would be taken for a thenable.
  const load = () => import('@capacitor/push-notifications');
  const listen = (attach: (module: Awaited<ReturnType<typeof load>>) => Promise<unknown>) =>
    void load().then(attach).catch(() => undefined);
  return {
    platform: Capacitor.getPlatform() === 'ios' ? 'apns' : 'fcm',
    info: () => PushSupport.info(),
    permission: async () => toPermission((await (await load()).PushNotifications.checkPermissions()).receive),
    requestPermission: async () => toPermission((await (await load()).PushNotifications.requestPermissions()).receive),
    register: async () => (await load()).PushNotifications.register(),
    unregister: async () => (await load()).PushNotifications.unregister(),
    onToken: (listener) =>
      listen((m) => m.PushNotifications.addListener('registration', ({ value }) => listener(value))),
    onTokenError: (listener) =>
      listen((m) => m.PushNotifications.addListener('registrationError', ({ error }) => listener(error))),
    onTap: (listener) =>
      listen((m) =>
        m.PushNotifications.addListener('pushNotificationActionPerformed', (action) => {
          if (action.actionId === 'tap') listener(action.notification.data);
        }),
      ),
    setOpenSession: (sessionId) => PushSupport.setOpenSession({ sessionId }),
  };
}

let native: PushNative | null = null;

/** This app's push support; null on the web, and in the Mac app until it is found. */
export function pushNative(): PushNative | null {
  if (!native && isCapacitorNative()) native = capacitorPush();
  return native;
}

/** The Mac app's, once its shell has said it has push (`availability.ts`). */
export function setMacPush(found: PushNative | null): void {
  native = found;
}
