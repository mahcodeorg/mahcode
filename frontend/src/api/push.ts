// Push notification routes of a daemon (`/api/push`). The full device token is
// sent on registration only; no response ever carries it back.

import type { ApiClient } from './http';

export type PushKind = 'turn_finished' | 'needs_input' | 'permission';

export const PUSH_KINDS: readonly PushKind[] = ['turn_finished', 'needs_input', 'permission'];

export interface PushRegistration {
  platform: 'apns' | 'fcm';
  token: string;
  app_id: string;
  environment: 'sandbox' | 'production';
  device_name?: string;
  include_title: boolean;
  kinds: PushKind[];
}

export interface PushDevice {
  id: string;
  platform?: 'apns' | 'fcm';
  token_suffix?: string;
  app_id?: string;
}

/** How many trailing characters of a token the daemon shows. */
export const TOKEN_SUFFIX_LENGTH = 6;

export interface PushServerStatus {
  available: boolean;
  reason: 'no_relay' | 'relay_not_configured' | null;
  /** Absent on an older daemon. */
  machine_id?: string | null;
  devices?: PushDevice[];
}

export interface PushTestResult {
  status: 'sent' | 'invalid_token' | 'unconfigured' | 'failed';
  reason?: string;
}

export function pushApi(api: ApiClient) {
  const http = api.workspaceClient();
  const device = (id: string) => `/api/push/devices/${encodeURIComponent(id)}`;
  return {
    status: () => http.request<PushServerStatus>('GET', '/api/push'),
    register: (body: PushRegistration) => http.request<PushDevice>('POST', '/api/push/devices', body),
    remove: (id: string) => http.request<void>('DELETE', device(id)),
    // The daemon waits for the relay and the store before it answers.
    test: (id: string) => http.request<PushTestResult>('POST', `${device(id)}/test`, undefined, 30_000),
  };
}
