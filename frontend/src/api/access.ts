// A personal bot's folders outside its own, and its requests for them
// (`/api/bots/{id}/access`). Matches `personal/access/routes.rs`.

import type { BotKind } from './bots';
import type { WorkspaceHttpClient } from './workspacesHttp';

export type AccessStatus = 'pending' | 'allowed' | 'read_only' | 'denied' | 'expired' | 'cancelled';
export type AccessAnswer = 'allow' | 'read_only' | 'deny';

export interface AccessRequest {
  id: string;
  bot_id: string;
  path: string;
  /** Read and change was asked for. */
  write: boolean;
  /** The bot's own words; empty while its chat is private. */
  reason: string;
  status: AccessStatus;
  created_at: number;
  decided_at: number | null;
  /** The chat message that told the bot the answer. */
  notice_id: string | null;
}

export interface SharedFolder {
  id: string;
  path: string;
  write: boolean;
  created_at: number;
  /** False when it moved, was replaced by a link, or can no longer be shared. */
  available: boolean;
}

/** A bot the owner can have requests sent through. */
export interface SendOption {
  bot_id: string;
  name: string;
  icon: string;
  color: string;
  kind: BotKind;
}

export interface BotAccess {
  /** The bot's own folder. */
  folder: string | null;
  folders: SharedFolder[];
  /** Waiting ones first, then the latest answers. */
  requests: AccessRequest[];
  /** Null sends through the system Telegram bot. */
  send_to: string | null;
  send_options: SendOption[];
  /** The system Telegram bot can reach the owner. */
  telegram: boolean;
}

export function botAccessApi(client: WorkspaceHttpClient, botId: string) {
  const base = `/api/bots/${encodeURIComponent(botId)}/access`;
  const call = (method: 'GET' | 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown) =>
    client.request<BotAccess>(method, `${base}${path}`, body);
  return {
    get: () => call('GET', ''),
    answer: (requestId: string, answer: AccessAnswer) =>
      call('POST', `/requests/${encodeURIComponent(requestId)}`, { answer }),
    add: (path: string, write: boolean) => call('POST', '/folders', { path, write }),
    remove: (folderId: string) => call('DELETE', `/folders/${encodeURIComponent(folderId)}`),
    sendTo: (viaBotId: string | null) => call('PUT', '/send-to', { bot_id: viaBotId }),
  };
}

export type BotAccessApi = ReturnType<typeof botAccessApi>;
