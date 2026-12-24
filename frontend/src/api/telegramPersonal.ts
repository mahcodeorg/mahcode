// The personal bots' Telegram bot, its invitations and pairings
// (`/api/v1/telegram/personal/*`). No response ever contains the bot token.

import type { ApiClient } from './http';
import type { TelegramStatus } from './telegram';

export interface PersonalTelegramBot {
  bot_id: string;
  name: string;
  icon: string;
  color: string;
  paired: { name: string; username: string | null; linked_at: number } | null;
  /** The open single-use link, until it is used, cancelled or expires. */
  invite: { url: string; expires_at: number; qr: string[] } | null;
}

export interface PersonalTelegramStatus extends TelegramStatus {
  bots: PersonalTelegramBot[];
}

const UPSTREAM_TIMEOUT_MS = 30_000;

export function personalTelegramApi(api: ApiClient) {
  const http = api.workspaceClient();
  const call = (method: 'GET' | 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown) =>
    http.request<PersonalTelegramStatus>(method, `/api/v1/telegram/personal/${path}`, body, UPSTREAM_TIMEOUT_MS);
  const bot = (id: string) => `bots/${encodeURIComponent(id)}`;
  return {
    status: () => call('GET', 'status'),
    connect: (token: string) => call('POST', 'connect', { token }),
    disconnect: () => call('POST', 'disconnect'),
    setEnabled: (enabled: boolean) => call('PUT', 'enabled', { enabled }),
    invite: (botId: string) => call('POST', `${bot(botId)}/invite`),
    cancelInvite: (botId: string) => call('DELETE', `${bot(botId)}/invite`),
    unpair: (botId: string) => call('DELETE', `${bot(botId)}/pairing`),
  };
}
