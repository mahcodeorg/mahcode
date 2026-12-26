// TypeScript contract and HTTP helpers for Project Bots.
// Matches `crates/mahcode-server/src/routes_bots.rs`, `db_bots.rs`, and
// `bot_compactor.rs`.

import type { UtilitySection } from './utilityModels';
import type { QuotaBlockInfo, SessionStatus, Uuid } from './types';
import type { SessionAttention } from './workspaces';
import type { WorkspaceHttpClient } from './workspacesHttp';
import { MODEL_ACTION_TIMEOUT_MS } from './workspacesHttp';

export const DEFAULT_AUTO_COMPACT_TOKENS = 300_000;
/** New personal bots; the daemon lowers it for a model with a smaller window. */
export const PERSONAL_AUTO_COMPACT_TOKENS = 200_000;
export const DEFAULT_KEEP_RECENT_TURNS = 3;

export const BOT_COLORS = ['purple', 'blue', 'emerald', 'amber', 'rose', 'slate'] as const;
export type BotColor = (typeof BOT_COLORS)[number];

export const BOT_ICONS = ['bot', 'shield', 'zap', 'compass', 'terminal', 'sparkles'] as const;
export type BotIcon = (typeof BOT_ICONS)[number];

/** What a bot is: it manages a project, or assists one person. */
export type BotKind = 'project' | 'personal';

export const PERMISSION_KEYS = [
  'files',
  'files_elsewhere',
  'commands',
  'web',
  'browser',
  'schedules',
  'memory',
  'mahcode',
  'mcp',
] as const;
export type PermissionKey = (typeof PERMISSION_KEYS)[number];

/** The switches of a personal bot. A missing one is off. */
export type BotPermissions = Partial<Record<PermissionKey, boolean>>;

/** One switch as the daemon describes it for a model (`GET /api/bot-permissions`). */
export interface PermissionInfo {
  key: PermissionKey;
  label: string;
  help: string;
  default: boolean;
  /** The switch this one needs. */
  requires: PermissionKey | null;
  /** Set when the model's engine cannot enforce the switch. */
  note: string | null;
  /** What applies to this switch while the bot is locked to its folder. */
  locked_note?: string | null;
  /** Has no effect while the bot is locked. */
  needs_unlock?: boolean;
}

/** Something the folder lock refused (`GET /api/bots/{id}/blocked`). */
export interface BlockedAttempt {
  /** RFC 3339. */
  at: string;
  tool: string;
  detail: string;
}

/** Persisted metadata for a bot (`BotRecord`). */
export interface BotRecord {
  /** Missing on older daemons, which only have project bots. */
  kind?: BotKind;
  /** Personal bots only. */
  permissions?: BotPermissions | null;
  /** True when mahcode made the folder, so it may offer to delete it. */
  folder_created?: boolean;
  id: string;
  project_id: string;
  session_id: Uuid;
  name: string;
  /** Short human-facing summary of what the bot is for. */
  description?: string | null;
  icon: string;
  color: string;
  instructions: string;
  compactor_model: string | null;
  compactor_prompt: string | null;
  auto_compact_tokens: number | null;
  auto_compact_on_idle: boolean;
  /** Keep a Bot Context page. Missing on daemons that do not support it. */
  context_enabled?: boolean;
  /** Automatically schedule a one-time follow-up after 5h quota resets. Missing on older daemons. */
  quota_resume_enabled?: boolean;
  keep_recent_turns: number;
  created_at: number;
  updated_at: number;
}

/** Non-destructive split-tail compaction checkpoint (`BotCheckpointRecord`). */
export interface BotCheckpointRecord {
  id: string;
  bot_id: string | null;
  session_id: Uuid;
  summary: string;
  tail_start_message_id: string | null;
  divider_message_id: string | null;
  compactor_model: string;
  context_tokens_before: number | null;
  pending_external_seed: boolean;
  created_at: number;
}

/** Enriched bot representation returned by REST endpoints (`BotView`). */
export interface BotView extends BotRecord {
  /** Which utility model does this bot's background work. Missing on older daemons. */
  utility?: UtilitySection;
  status: SessionStatus;
  compacting?: boolean;
  /** The chat is being summarized for a model switch. */
  summarizing?: boolean;
  unread: boolean;
  /** True when the latest compaction checkpoint is newer than `last_read_at` (or never read). */
  compacted_since_read?: boolean;
  attention: SessionAttention | null;
  context_tokens: number | null;
  selected_model: string | null;
  managed_session_count: number;
  schedule_count: number;
  latest_checkpoint: BotCheckpointRecord | null;
  /** A personal bot's folder. */
  folder?: string | null;
  /** Who a personal bot belongs to, e.g. "Dad"; empty when not said. */
  belongs_to?: string;
  /** Folder requests of a personal bot that wait for the owner. */
  access_waiting?: number;
  /** A personal bot's chat is hidden from the apps. */
  private?: boolean;
  /** Private, and the paired person has not been told yet. */
  private_notice_pending?: boolean;
  /** Telegram settings. Missing on daemons without the integration. */
  telegram_enabled?: boolean;
  telegram_important?: boolean;
  /** Custom header emoji; empty for the avatar's default. */
  telegram_emoji?: string;
  telegram_default_emoji?: string;
  /** Active quota-limit block on the bot's session or most recent faulted managed session. */
  quota_blocked?: QuotaBlockInfo | null;
}

/** Body for `POST /api/projects/{project_id}/bots` (`CreateBotRequest`). */
export interface CreateBotRequest {
  name: string;
  description?: string;
  icon?: string;
  color?: string;
  instructions?: string;
  model?: string;
  compactor_model?: string;
  compactor_prompt?: string;
  auto_compact_tokens?: number;
  auto_compact_on_idle?: boolean;
  context_enabled?: boolean;
  quota_resume_enabled?: boolean;
  keep_recent_turns?: number;
  /** Absent takes the default for new bots. */
  utility?: UtilitySection;
}

/** Body for `POST /api/personal-bots`. */
export interface CreatePersonalBotRequest extends CreateBotRequest {
  /** An existing folder; absent makes a new one. */
  folder?: string;
  permissions?: BotPermissions;
  belongs_to?: string;
}

/** Body for `POST /api/bots/{id}/fork`. */
export type ForkBotRequest = CreatePersonalBotRequest;

/** Body for `PATCH /api/bots/{id}` (`UpdateBotRequest`). */
export interface PatchBotRequest {
  utility?: UtilitySection;
  permissions?: BotPermissions;
  belongs_to?: string;
  telegram_enabled?: boolean;
  telegram_important?: boolean;
  /** Empty restores the avatar's default. */
  telegram_emoji?: string;
  name?: string;
  description?: string;
  icon?: string;
  color?: string;
  instructions?: string;
  compactor_model?: string | null;
  compactor_prompt?: string | null;
  auto_compact_tokens?: number | null;
  auto_compact_on_idle?: boolean;
  context_enabled?: boolean;
  quota_resume_enabled?: boolean;
  keep_recent_turns?: number;
}

/** Response from `POST /api/bots/{id}/compact` (`BotCompactOutcome`). */
export interface BotCompactOutcome {
  checkpoint_id: string | null;
  summary: string | null;
  compactor_model: string | null;
  kept_tail_messages: number;
  compacted_messages: number;
  noop: boolean;
}

/** Pure route path builders for Project Bots endpoints. */
export const botRoutes = {
  list: (projectId?: string): string =>
    projectId ? `/api/bots?project_id=${encodeURIComponent(projectId)}` : '/api/bots',
  projectBots: (projectId: string): string =>
    `/api/projects/${encodeURIComponent(projectId)}/bots`,
  bot: (botId: string): string => `/api/bots/${encodeURIComponent(botId)}`,
  compact: (botId: string): string => `/api/bots/${encodeURIComponent(botId)}/compact`,
  fork: (botId: string): string => `/api/bots/${encodeURIComponent(botId)}/fork`,
  personal: '/api/personal-bots',
  blocked: (botId: string): string => `/api/bots/${encodeURIComponent(botId)}/blocked`,
  permissions: (model?: string | null): string =>
    model ? `/api/bot-permissions?model=${encodeURIComponent(model)}` : '/api/bot-permissions',
} as const;

export function isPersonalBot(bot: Pick<BotRecord, 'kind'>): boolean {
  return bot.kind === 'personal';
}

/**
 * `PUT /api/bots/{id}/private`. Making the chat visible needs the bot's name and
 * waits for Telegram to take the notice to the paired person.
 */
export function setBotPrivate(
  client: WorkspaceHttpClient,
  botId: string,
  isPrivate: boolean,
  confirmName?: string,
): Promise<BotView> {
  return client.request<BotView>(
    'PUT',
    `/api/bots/${encodeURIComponent(botId)}/private`,
    { private: isPrivate, confirm_name: confirmName },
    90_000,
  );
}

/** `POST /api/personal-bots` */
export function createPersonalBot(
  client: WorkspaceHttpClient,
  body: CreatePersonalBotRequest,
): Promise<BotView> {
  return client.request<BotView>('POST', botRoutes.personal, body);
}

/** `GET /api/bot-permissions` */
export function listBotPermissions(
  client: WorkspaceHttpClient,
  model?: string | null,
): Promise<PermissionInfo[]> {
  return client.request<PermissionInfo[]>('GET', botRoutes.permissions(model));
}

/** `GET /api/bots/{id}/blocked`, newest first. */
export function listBlockedAttempts(
  client: WorkspaceHttpClient,
  botId: string,
): Promise<BlockedAttempt[]> {
  return client.request<BlockedAttempt[]>('GET', botRoutes.blocked(botId));
}

/** `GET /api/bots` (optional `?project_id=...`) */
export function listBots(client: WorkspaceHttpClient, projectId?: string): Promise<BotView[]> {
  return client.request<BotView[]>('GET', botRoutes.list(projectId));
}

/** `GET /api/projects/{project_id}/bots` */
export function listProjectBots(client: WorkspaceHttpClient, projectId: string): Promise<BotView[]> {
  return client.request<BotView[]>('GET', botRoutes.projectBots(projectId));
}

/** `POST /api/projects/{project_id}/bots` */
export function createBot(
  client: WorkspaceHttpClient,
  projectId: string,
  body: CreateBotRequest,
): Promise<BotView> {
  return client.request<BotView>('POST', botRoutes.projectBots(projectId), body);
}

/** `GET /api/bots/{id}` */
export function getBot(client: WorkspaceHttpClient, botId: string): Promise<BotView> {
  return client.request<BotView>('GET', botRoutes.bot(botId));
}

/** `PATCH /api/bots/{id}` */
export function updateBot(
  client: WorkspaceHttpClient,
  botId: string,
  patch: PatchBotRequest,
): Promise<BotView> {
  return client.request<BotView>('PATCH', botRoutes.bot(botId), patch);
}

/** `DELETE /api/bots/{id}`. `deleteFolder` applies to a folder mahcode made. */
export function deleteBot(
  client: WorkspaceHttpClient,
  botId: string,
  deleteFolder = false,
): Promise<{ deleted: boolean; id: string }> {
  const path = deleteFolder ? `${botRoutes.bot(botId)}?delete_folder=true` : botRoutes.bot(botId);
  return client.request<{ deleted: boolean; id: string }>('DELETE', path);
}

/** `POST /api/bots/{id}/fork` */
export function forkBot(
  client: WorkspaceHttpClient,
  botId: string,
  body: ForkBotRequest,
): Promise<BotView> {
  return client.request<BotView>('POST', botRoutes.fork(botId), body);
}

/** `POST /api/bots/{id}/compact` */
export function compactBot(
  client: WorkspaceHttpClient,
  botId: string,
): Promise<BotCompactOutcome> {
  return client.request<BotCompactOutcome>('POST', botRoutes.compact(botId), undefined, MODEL_ACTION_TIMEOUT_MS);
}
