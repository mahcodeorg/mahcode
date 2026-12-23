// Settings routes of the Telegram integration (`/api/v1/telegram/*`).
// No response ever contains the bot token.

import type { ApiClient } from './http';

export interface TelegramStatus {
  state: 'not_connected' | 'connecting' | 'connected' | 'linked' | 'error';
  enabled: boolean;
  /** False over the relay: the daemon refuses changes that grant access. */
  can_manage: boolean;
  bot: { name: string; username: string } | null;
  accounts: { user_id: string; name: string; username: string | null; linked_at: number }[];
  link: { url: string; expires_at: number; qr: string[] } | null;
  error: { code: string; message: string } | null;
}

/** `connect` and `test` wait for Telegram itself, which can be slow. */
const UPSTREAM_TIMEOUT_MS = 30_000;

export function telegramApi(api: ApiClient) {
  const http = api.workspaceClient();
  const call = (method: 'GET' | 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown) =>
    http.request<TelegramStatus>(method, `/api/v1/telegram/${path}`, body, UPSTREAM_TIMEOUT_MS);
  return {
    status: () => call('GET', 'status'),
    connect: (token: string) => call('POST', 'connect', { token }),
    disconnect: () => call('POST', 'disconnect'),
    renewCode: () => call('POST', 'link-code'),
    unlink: (userId: string) => call('DELETE', `links/${encodeURIComponent(userId)}`),
    test: () => call('POST', 'test'),
    setEnabled: (enabled: boolean) => call('PUT', 'enabled', { enabled }),
  };
}
