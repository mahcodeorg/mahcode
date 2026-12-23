// TypeScript contract and HTTP helpers for Project Bots.
// Matches `crates/mahcode-server/src/routes_bots.rs`, `db_bots.rs`, and
// `bot_compactor.rs`.

import type { SessionStatus, Uuid } from './types';
import type { SessionAttention } from './workspaces';
import type { WorkspaceHttpClient } from './workspacesHttp';
import { MODEL_ACTION_TIMEOUT_MS } from './workspacesHttp';

export const MAX_BOTS_PER_PROJECT = 4;
export const DEFAULT_AUTO_COMPACT_TOKENS = 300_000;
export const DEFAULT_KEEP_RECENT_TURNS = 3;

export const BOT_COLORS = ['purple', 'blue', 'emerald', 'amber', 'rose', 'slate'] as const;
export type BotColor = (typeof BOT_COLORS)[number];

export const BOT_ICONS = ['bot', 'shield', 'zap', 'compass', 'terminal', 'sparkles'] as const;
export type BotIcon = (typeof BOT_ICONS)[number];

/** Persisted metadata for a project-scoped manager bot (`BotRecord`). */
export interface BotRecord {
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
  status: SessionStatus;
  compacting?: boolean;
  unread: boolean;
  attention: SessionAttention | null;
  context_tokens: number | null;
  selected_model: string | null;
  managed_session_count: number;
  schedule_count: number;
  latest_checkpoint: BotCheckpointRecord | null;
  /** Telegram settings. Missing on daemons without the integration. */
  telegram_enabled?: boolean;
  telegram_important?: boolean;
  /** Custom header emoji; empty for the avatar's default. */
  telegram_emoji?: string;
  telegram_default_emoji?: string;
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
}

/** Body for `PATCH /api/bots/{id}` (`UpdateBotRequest`). */
export interface PatchBotRequest {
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
} as const;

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

/** `DELETE /api/bots/{id}` */
export function deleteBot(
  client: WorkspaceHttpClient,
  botId: string,
): Promise<{ deleted: boolean; id: string }> {
  return client.request<{ deleted: boolean; id: string }>('DELETE', botRoutes.bot(botId));
}

/** `POST /api/bots/{id}/compact` */
export function compactBot(
  client: WorkspaceHttpClient,
  botId: string,
): Promise<BotCompactOutcome> {
  return client.request<BotCompactOutcome>('POST', botRoutes.compact(botId), undefined, MODEL_ACTION_TIMEOUT_MS);
}
