// Bot Context: the per-bot page of what is true right now.
// Contract: `/api/bots/{id}/context*`. JSON is snake_case, timestamps are epoch ms.

import type { ModelRetry } from './types';
import type { WorkspaceHttpClient } from './workspacesHttp';

export const CONTEXT_SECTIONS = [
  'focus',
  'active_work',
  'decisions',
  'preferences',
  'open_questions',
  'key_facts',
] as const;
export type BotContextSection = (typeof CONTEXT_SECTIONS)[number];

/** `archived` is still believed true but was taken off the page for room. */
export type BotContextStatus = 'active' | 'archived' | 'done' | 'outdated';
export type BotContextTrigger = 'compaction' | 'idle' | 'limit' | 'manual' | 'user';
export type BotContextStage = 'reading' | 'extracting' | 'verifying' | 'saving' | 'cleaning';

export interface BotContextItem {
  id: string;
  section: BotContextSection;
  text: string;
  status: BotContextStatus;
  pinned: boolean;
  edited_by: 'bot' | 'user';
  source_message_id: string | null;
  source_quote: string | null;
  created_at: number;
  updated_at: number;
  confirmed_at: number | null;
}

export interface BotContextProgress {
  stage: BotContextStage;
  chunk: number;
  chunks: number;
  retry?: ModelRetry;
  queued?: boolean;
}

export interface BotContext {
  enabled: boolean;
  /** The history is still being read for the first time; the bot gets no page. */
  building: boolean;
  version: number;
  updated_at: number | null;
  last_attempt_at: number | null;
  last_error: string | null;
  /** When the update that left `last_error` failed. */
  last_failed_at: number | null;
  /** How far the first reading got; null once it is finished. */
  read_messages: number | null;
  total_messages: number | null;
  updating: boolean;
  /** Notes and shortening are off until this utility model is chosen. */
  utility_missing?: 'general' | 'private' | null;
  /** Where the running update is; absent before its first stage and on older daemons. */
  progress?: BotContextProgress | null;
  pending_messages: number;
  /** Exactly what the bot would be given now. */
  rendered: string;
  rendered_chars: number;
  budget_chars: number;
  /** Items in every status. */
  items: BotContextItem[];
}

export type BotContextAction =
  | 'add'
  | 'update'
  | 'confirm'
  | 'done'
  | 'outdated'
  | 'archive'
  | 'delete'
  | 'undo';

export interface BotContextChange {
  id: string;
  item_id: string;
  action: BotContextAction;
  actor: 'bot' | 'user';
  trigger: BotContextTrigger;
  before: BotContextItem | null;
  after: BotContextItem | null;
  quote: string | null;
  created_at: number;
  undone: boolean;
}

export interface NewContextItem {
  section: BotContextSection;
  text: string;
  pinned?: boolean;
}

export interface PatchContextItem {
  section?: BotContextSection;
  text?: string;
  status?: BotContextStatus;
  pinned?: boolean;
}

const base = (botId: string) => `/api/bots/${encodeURIComponent(botId)}/context`;

export function getBotContext(client: WorkspaceHttpClient, botId: string): Promise<BotContext> {
  return client.request<BotContext>('GET', base(botId));
}

export function updateBotContext(client: WorkspaceHttpClient, botId: string): Promise<{ started: boolean }> {
  return client.request<{ started: boolean }>('POST', `${base(botId)}/update`);
}

export function addContextItem(
  client: WorkspaceHttpClient,
  botId: string,
  item: NewContextItem,
): Promise<BotContextItem> {
  return client.request<BotContextItem>('POST', `${base(botId)}/items`, item);
}

export function patchContextItem(
  client: WorkspaceHttpClient,
  botId: string,
  itemId: string,
  patch: PatchContextItem,
): Promise<BotContextItem> {
  return client.request<BotContextItem>('PATCH', `${base(botId)}/items/${encodeURIComponent(itemId)}`, patch);
}

export function deleteContextItem(client: WorkspaceHttpClient, botId: string, itemId: string): Promise<void> {
  return client.request<void>('DELETE', `${base(botId)}/items/${encodeURIComponent(itemId)}`);
}

export interface BotContextChangePage {
  /** Newest first. */
  changes: BotContextChange[];
  /** `before` for the next page; null at the end. Absent on older daemons, which cannot page. */
  next_cursor?: string | null;
}

export function listContextChanges(
  client: WorkspaceHttpClient,
  botId: string,
  { limit, before }: { limit: number; before?: string },
): Promise<BotContextChangePage> {
  const cursor = before === undefined ? '' : `&before=${encodeURIComponent(before)}`;
  return client.request<BotContextChangePage>('GET', `${base(botId)}/changes?limit=${limit}${cursor}`);
}

export function undoContextChange(client: WorkspaceHttpClient, botId: string, changeId: string): Promise<void> {
  return client.request<void>('POST', `${base(botId)}/changes/${encodeURIComponent(changeId)}/undo`);
}
