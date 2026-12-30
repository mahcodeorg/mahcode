// TypeScript mirrors of the mahcode daemon's serde wire shapes.
//
// Sources of truth (Rust):
// - crates/mahcode-server/src/routes.rs        (HealthResponse, ModelInfo, request bodies)
// - crates/mahcode-server/src/db.rs            (ProjectRecord, SessionRecord, MessageRecord, ToolCallRecord)
// - crates/mahcode-server/src/ws.rs            (ClientCommand, ServerMessage)
// - crates/mahcode-core/src/event.rs           (SystemEvent, QuestionOption)
// - crates/mahcode-core/src/model.rs           (Role, SessionStatus, TokenUsage)
// - crates/mahcode-core/src/tool.rs            (PermissionCapability, PermissionDecision)

/** UUID string (SessionId / MessageId serialize as plain UUID strings). */
export type Uuid = string;
/** RFC 3339 timestamp produced by chrono's `DateTime<Utc>`. */
export type Timestamp = string;

import type { BotContextStage, BotContextTrigger } from './botContext';
import type { ActiveCombine, CombineEvent } from './combine';
import type { ProjectWorkspaceFields, SessionWorkspaceFields, WatchCommand, WatchingMessage, WorkspaceEvent } from './workspaces';
import type { UiStateEvent } from './uiState';
import type { UsageUpdatedEvent } from './usage';
import type { SessionPermissionInfo } from './permissions';

export type Role = 'system' | 'user' | 'assistant' | 'tool';
export type SessionStatus = 'running' | 'idle' | 'faulted' | 'completed';
export type PermissionCapability = 'read' | 'write' | 'shell' | 'automation';
export type PermissionDecision = 'allow_once' | 'allow_directory' | 'deny';

export interface TokenUsage {
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  /** Prompt size of the latest model call this record represents; absent on older rows. */
  context_tokens?: number | null;
  /** Context window the engine reported for this turn's model; wins over the catalog. */
  context_window?: number | null;
}

export interface HealthResponse {
  status: string;
  version: string;
  /** The daemon's system (`windows`, `linux`, `macos`); absent on older ones. */
  os?: string;
}

export interface ApiErrorBody {
  error: string;
}

/** Workspace-era fields (`ProjectWorkspaceFields`) are optional: absent on older daemons. */
export interface ProjectRecord extends ProjectWorkspaceFields {
  id: string;
  path: string;
  name: string;
  created_at: Timestamp;
  /** Parent project when nested in the sidebar (one level); `null`/absent → top level. */
  parent_project_id?: string | null;
}

/** `PATCH /api/projects/{id}`: manual order and sidebar nesting. */
export interface PatchProjectRequest {
  sort_order?: number | null;
  parent_project_id?: string | null;
}

/** Structured metadata persisted on a session that hit a provider quota limit. */
export interface QuotaBlockInfo {
  provider: string;
  provider_label: string;
  group_label?: string | null;
  window_label?: string | null;
  resets_at?: string | null;
  resume_at?: string | null;
  raw_message: string;
  hit_at: string;
  auto_resume_scheduled: boolean;
  auto_resume_at?: string | null;
}

/** Workspace-era fields (`SessionWorkspaceFields`) are optional: absent on older daemons. */
export interface SessionRecord
  extends SessionWorkspaceFields,
    Partial<SessionPermissionInfo> {
  id: Uuid;
  project_id: string;
  parent_session_id: Uuid | null;
  /** Session that owns/attached this session; absent on older daemons. */
  owner_session_id?: Uuid | null;
  /** When true, hides this session from the main sidebar and workspace/worktree lists. */
  hidden?: boolean;
  agent: string;
  title: string | null;
  status: SessionStatus;
  /** Set for a session of a private bot; its chat is not shown. */
  private?: boolean;
  selected_model?: string | null;
  model_selected_at?: Timestamp | null;
  last_outcome?: string | null;
  /** Why the last run failed; only on `GET /api/sessions/{id}`. */
  last_error?: string | null;
  created_at: Timestamp;
  updated_at: Timestamp;
  status_changed_at?: Timestamp | null;
  /** When the session was pinned; absent on daemons without pin support. */
  pinned_at?: Timestamp | null;
  /** When the session was archived; absent on daemons without archive support. */
  archived_at?: Timestamp | null;
  /** Automation whose run created this session; absent on older daemons. */
  automation_id?: string | null;
  /** Timestamp of the newest message; absent when the session has none or on older daemons. */
  last_message_at?: Timestamp | null;
  /** Number of persisted messages; absent on older daemons or sessions without any. */
  message_count?: number;
  /** Prompt size of the latest model call (the context size); absent when unknown. */
  context_tokens?: number | null;
  /** Context window reported by the engine for the latest turn; wins over the catalog window. */
  context_window?: number | null;
  /** Idle time-to-live in seconds before the session is removed; absent when unlimited. */
  ttl_seconds?: number | null;
  /** Optional per-session working directory override (e.g. an isolated git worktree). */
  working_dir?: string | null;
  /** Active cross-engine migration on the daemon, if one is currently in flight. */
  migration?: ActiveMigration | null;
  /** Active session handoff on the daemon, if one is currently in flight. */
  handoff?: ActiveHandoff | null;
  /** Active multi-session combine job lock snapshot, if currently locked. */
  combining?: ActiveCombine | null;
  /** True while a compaction (bot or `/compact`) is actively running on the daemon. */
  compacting?: boolean;
  /** Active quota-limit block metadata when this session hit a provider quota limit. */
  quota_blocked?: QuotaBlockInfo | null;
  /** Start time and stage of the running progress card, if there is one. */
  summary_progress?: SummaryProgressSnapshot | null;
  /**
   * Frontend-only marker: the session is being summarized, compacted, handed off, or combined.
   * Derived from the live `session_migration_*` / `compaction_*` / `session_handoff_*` / `session_combine_*` events.
   */
  activity?: SessionActivity | null;
}

/** What the daemon is currently doing to a session's context. */
export type SessionActivity = 'migrating' | 'summarizing' | 'handoff' | 'combining' | 'compacting';

export type MigrationStrategy = 'as_is' | 'summarize' | 'fresh';

/** A running compaction, handoff or migration, as the daemon tracks it. */
export interface SummaryProgressSnapshot {
  /** Milliseconds since the operation started, one per running operation. */
  compaction_ms?: number;
  handoff_ms?: number;
  migration_ms?: number;
  words: number;
  writing: boolean;
  thinking: boolean;
  queued: boolean;
  retry?: ModelRetry | null;
}

export type CompactionLiveStatus = 'running' | 'completed' | 'failed' | 'stopped';
export type CompactionLiveStage = 'waiting' | 'reading' | 'thinking' | 'writing';

export interface CompactionInputItem {
  role: string;
  chars: number;
  preview: string;
  created_at: number;
}

export interface CompactionLiveInput {
  total_messages: number;
  older_message_count: number;
  kept_tail_count: number;
  kept_turns: number;
  tokens_before: number;
  context_tokens_before?: number | null;
  has_previous_checkpoint: boolean;
  previous_checkpoint_chars: number;
  previous_checkpoint_preview?: string | null;
  input_chars: number;
  older_messages: CompactionInputItem[];
  omitted_messages: number;
}

export interface CompactionLiveSnapshot {
  seq?: number;
  active: boolean;
  status: CompactionLiveStatus;
  model?: string | null;
  started_at_ms: number;
  elapsed_ms: number;
  stage: CompactionLiveStage;
  queued: boolean;
  retry?: ModelRetry | null;
  attempt: number;
  quality_retry_reason?: string | null;
  input?: CompactionLiveInput | null;
  thinking_text: string;
  thinking_chars: number;
  thinking_truncated: boolean;
  output_text: string;
  output_chars: number;
  output_truncated: boolean;
  words: number;
  tokens_after?: number | null;
  compacted_message_count?: number | null;
  error?: string | null;
}

export interface CompactionLiveResponse {
  live: CompactionLiveSnapshot | null;
}

/** A session handoff that is currently running on the daemon. */
export interface ActiveHandoff {
  /** Model writing the handoff summary. */
  model: string;
  /** Whether the current session is replaced instead of a new one created. */
  override_current: boolean;
}

export interface ActiveMigration {
  from: string;
  from_key: string;
  to: string;
  to_key: string;
  model: string | null;
  strategy: string;
  summary_model: string | null;
  headline: string;
}

export interface MigrationPreviewResponse {
  /** The person has to choose before the message is sent. */
  required: boolean;
  from: string;
  from_key: string;
  to: string;
  to_key: string;
  model_label: string;
  /** Messages the new model would receive with nothing left out. */
  messages: number;
  /** How many of them "continue as is" hands over. */
  carried: number;
  /** And how many it leaves out. */
  omitted: number;
  fits: boolean;
  /** A model can write the summary. */
  summary_available: boolean;
}

export interface SessionGitStatus {
  is_git_repo: boolean;
  current_branch: string | null;
  branches: string[];
  is_dirty: boolean;
  is_worktree: boolean;
  working_dir: string;
  has_messages: boolean;
}

export interface CreateWorktreeResponse {
  session: SessionRecord;
  git: SessionGitStatus;
  created_new_session: boolean;
}

export interface ToolCallRecord {
  id: string;
  session_id: Uuid;
  message_id: Uuid | null;
  tool_name: string;
  arguments: unknown;
  result: string | null;
  is_error: boolean;
  duration_ms: number | null;
  created_at: Timestamp;
  /** Child session spawned by a `subagent`/`spawn_agent` call, when the daemon could link it. */
  child_session_id?: Uuid;
  /** Persisted status of the linked child session, when the daemon knows it. */
  child_status?: 'running' | 'completed' | 'failed' | 'idle';
}

/** A message sent into a running turn that the agent has not picked up yet. */
export interface WaitingMessage {
  id: Uuid;
  content: string;
  can_force: boolean;
  forcing: boolean;
  /** Held until a compaction ends; it then runs as a turn of its own. */
  after_compaction?: boolean;
  /** Why this message is held (`"compaction"` or `"quota_reset"`). */
  hold_reason?: 'compaction' | 'quota_reset' | string | null;
  /** RFC3339 UTC timestamp when a quota-held message is eligible to resume. */
  resume_at?: string | null;
  origin_session_id?: Uuid | null;
  origin_title?: string | null;
  via?: 'telegram' | 'mailbox' | 'automation' | null;
}

export interface MessageRecord {
  id: Uuid;
  session_id: Uuid;
  role: Role;
  content: string;
  thinking: string | null;
  token_usage: TokenUsage | null;
  created_at: Timestamp;
  tool_calls?: ToolCallRecord[];
  origin_session_id?: Uuid | null;
  origin_title?: string | null;
  /** How the message arrived when not from a mahcode client. */
  via?: 'telegram' | 'mailbox' | 'automation' | null;
}

/** `POST /api/sessions/{id}/attachments` body (crates/mahcode-server/src/routes_attachments.rs). */
export interface UploadAttachmentRequest {
  /** Standard base64 of the image bytes. */
  data: string;
  mime_type?: string;
}

/** A stored image attachment; `path` is the absolute daemon-side file path. */
export interface AttachmentRecord {
  name: string;
  path: string;
  mime_type: string;
  size: number;
  /** Lines to append to the message (uploads in pieces). */
  lines?: string[];
}

/** `POST /api/sessions/{id}/uploads` answer (crates/mahcode-server/src/routes_uploads.rs). */
export interface UploadStartResponse {
  upload_id: string;
  chunk_size: number;
}

/** Answer to one piece; `attachment` once the file is whole. */
export interface UploadPieceResponse {
  received: number;
  attachment?: AttachmentRecord | null;
}

/** `ModelInfo` is serialized with `rename_all = "camelCase"`. */
export interface ModelInfo {
  id: string;
  provider: string;
  name: string;
  status: 'configured' | 'discovered' | string;
  isActive: boolean;
  contextWindowTokens?: number;
  reasoning?: boolean;
  reasoningEfforts?: string[];
  /** Older/pinned version: hidden behind the picker's "More models" row when not searching. */
  secondary?: boolean;
}

export interface CreateSessionRequest {
  project_id: string;
  agent: string;
  title?: string | null;
  parent_session_id?: string | null;
}

export interface CreateProjectRequest {
  path: string;
  name: string;
}

export interface UpdateSessionRequest {
  title?: string;
  selected_model?: string;
  pinned?: boolean;
  archived?: boolean;
  migration_strategy?: MigrationStrategy;
  migration_summary_model?: string;
}

export interface CancelResponse {
  cancelled: boolean;
  session_id: string;
}

export interface HandoffResponse {
  session: SessionRecord;
  summary: string;
  model: string;
}

/** A utility model request that failed and is about to be repeated. */
export interface ModelRetry {
  attempt: number;
  max_retries: number;
  retry_in_seconds: number;
  error: string;
}

export type HandoffStreamEvent =
  | { type: 'status'; stage: string; model?: string }
  | { type: 'thinking'; delta: string }
  | { type: 'delta'; delta: string }
  | ({ type: 'done' } & HandoffResponse)
  | ({ type: 'retry'; discard: boolean } & ModelRetry)
  | { type: 'queued'; waiting: boolean }
  | { type: 'error'; message: string };

export interface HandoffModelPreference {
  model: string | null;
  /** Nothing names a model, so background jobs wait; absent on older daemons. */
  off?: boolean;
  /** `private` when the chat asked about uses the Private utility model. */
  section?: 'general' | 'private';
}

export interface QuestionOption {
  label: string;
  description: string;
  recommended: boolean;
}

// ---------------------------------------------------------------------------
// Background processes (crates/mahcode-core; docs/background-processes.md)
// ---------------------------------------------------------------------------

export type ProcessEngine = 'native' | 'antigravity' | 'claude_code';
export type ProcessStatus = 'running' | 'exited' | 'killed' | 'lost';

/** A long-running command an agent started (native shell or an engine's background task). */
export interface BackgroundProcess {
  id: string;
  session_id: Uuid;
  engine: ProcessEngine;
  command: string;
  cwd: string | null;
  status: ProcessStatus;
  exit_code: number | null;
  pid: number | null;
  started_at: Timestamp;
  ended_at: Timestamp | null;
  log_path: string;
  killable: boolean;
  detached: boolean;
  /** Tool call that started it (links the transcript card to the panel row). */
  tool_call_id: string | null;
}

/** `GET /api/processes/{id}/log` */
export interface ProcessLogResponse {
  text: string;
  truncated: boolean;
}

// ---------------------------------------------------------------------------
// SystemEvent (internally tagged by `type`, snake_case)
// ---------------------------------------------------------------------------

export type SystemEvent =
  | { type: 'token_delta'; session_id: Uuid; message_id: Uuid; delta: string }
  | {
      type: 'provider_retry';
      session_id: Uuid;
      message_id: Uuid;
      attempt: number;
      max_retries: number;
      error: string;
      retry_in_seconds: number;
    }
  /** The model began generating a tool call; `tool_started` follows. */
  | { type: 'tool_call_pending'; session_id: Uuid; message_id: Uuid; call_id: string; tool_name: string }
  | {
      type: 'tool_started';
      session_id: Uuid;
      message_id: Uuid;
      call_id: string;
      tool_name: string;
      arguments?: unknown;
    }
  | {
      type: 'tool_completed';
      session_id: Uuid;
      message_id: Uuid;
      call_id: string;
      is_error: boolean;
      output?: string | null;
    }
  | {
      type: 'subagent_spawned';
      parent_session_id: Uuid;
      child_session_id: Uuid;
      call_id?: string | null;
      agent: string;
      model_id?: string;
    }
  | {
      type: 'subagent_completed';
      parent_session_id: Uuid;
      child_session_id: Uuid;
      success: boolean;
      summary?: string | null;
    }
  | {
      type: 'question_requested';
      session_id: Uuid;
      message_id: Uuid;
      call_id: string;
      question: string;
      options: QuestionOption[];
      multi: boolean;
    }
  | { type: 'session_created'; session_id: Uuid }
  | { type: 'session_status_changed'; session_id: Uuid; status: SessionStatus }
  | {
      type: 'watchdog_status';
      session_id: Uuid;
      enabled: boolean;
      available?: boolean;
      frequency_seconds: number | null;
      running: boolean;
    }
  | {
      type: 'project_compaction_settings';
      session_id: Uuid;
      model: string | null;
      context_limit: number | null;
      session_model_context_window: number | null;
      custom_prompt: boolean;
      settings_valid: boolean;
    }
  | { type: 'watchdog_thinking_delta'; session_id: Uuid; delta: string }
  | { type: 'watchdog_message'; session_id: Uuid; message_id: Uuid; kind: string; content: string }
  | { type: 'error_occurred'; session_id: Uuid | null; message: string }
  | { type: 'thinking_delta'; session_id: Uuid; message_id: Uuid; delta: string }
  | {
      type: 'step_progress';
      session_id: Uuid;
      step_index: number;
      token_usage: TokenUsage;
      duration_ms: number;
    }
  | { type: 'compaction_started'; session_id: Uuid }
  | {
      type: 'compaction_completed';
      session_id: Uuid;
      original_message_count: number;
      compacted_message_count: number;
      tokens_before: number;
      tokens_after: number;
      summary?: string;
    }
  | { type: 'turn_completed'; session_id: Uuid; duration_ms: number }
  | { type: 'session_idle'; session_id: Uuid }
  | { type: 'session_renamed'; session_id: Uuid; title: string }
  | { type: 'session_model_changed'; session_id: Uuid; selected_model: string | null }
  | {
      type: 'session_metadata_changed';
      session_id: Uuid;
      pinned_at: Timestamp | null;
      archived_at: Timestamp | null;
      /** Present when the session moved to another workspace (§4.5). */
      workspace_id?: Uuid | null;
    }
  | { type: 'session_deleted'; session_id: Uuid }
  | { type: 'process_started'; session_id: Uuid; process: BackgroundProcess }
  /** `tail` is the last ≤ 4 KB of the log: replace, never append. */
  | { type: 'process_output'; session_id: Uuid; process_id: string; tail: string }
  | { type: 'process_finished'; session_id: Uuid; process: BackgroundProcess }
  | { type: 'user_message_added'; session_id: Uuid; message_id: Uuid; content: string; origin_session_id?: Uuid | null; origin_title?: string | null; via?: 'telegram' | 'mailbox' | 'automation' | null }
  | { type: 'message_added'; session_id: Uuid; message_id: Uuid; role: string; content: string }
  | { type: 'session_history_changed'; session_id: Uuid }
  | {
      type: 'session_migration_started';
      session_id: Uuid;
      from: string;
      from_key: string;
      to: string;
      to_key: string;
      model?: string | null;
      strategy: string;
      summary_model?: string | null;
      headline: string;
    }
  | {
      type: 'session_migration_finished';
      session_id: Uuid;
      headline: string;
      carried: number;
      omitted: number;
      method: string;
    }
  | { type: 'session_summary_progress'; session_id: Uuid; delta: string; thinking?: boolean; words?: number }
  | ({ type: 'utility_retry'; session_id: Uuid; discard_preview: boolean } & ModelRetry)
  | { type: 'utility_queued'; session_id: Uuid; waiting: boolean }
  | { type: 'waiting_messages_changed'; session_id: Uuid; messages: WaitingMessage[]; taken?: Uuid[] }
  | { type: 'session_handoff_started'; session_id: Uuid; model: string; override_current?: boolean }
  | {
      type: 'session_handoff_finished';
      session_id: Uuid;
      new_session_id?: Uuid | null;
      error?: string | null;
    }
  | {
      type: 'reflection_started';
      run_id: string;
    }
  | {
      type: 'reflection_finished';
      run_id: string;
      status: string;
      added: number;
      updated: number;
      superseded: number;
      sessions_seen: number;
    }
  | {
      type: 'bot_context_update_started';
      session_id: Uuid;
      bot_id: string;
      trigger: BotContextTrigger;
    }
  | {
      type: 'bot_context_progress';
      session_id: Uuid;
      bot_id: string;
      trigger: BotContextTrigger;
      stage: BotContextStage;
      chunk: number;
      chunks: number;
      retry?: ModelRetry;
      /** The stage's model request waits for a free slot. */
      queued?: boolean;
    }
  | {
      type: 'bot_context_update_finished';
      session_id: Uuid;
      bot_id: string;
      trigger: BotContextTrigger;
      ok: boolean;
      added: number;
      updated: number;
      archived: number;
      version: number;
      error: string | null;
    }
  | { type: 'bot_context_changed'; session_id: Uuid; bot_id: string; version: number }
  /** Read `GET /api/bots/{id}/access` again. */
  | { type: 'bot_access_changed'; session_id: Uuid; bot_id: string }
  /** Read `GET /api/bots/{id}/mailbox` again. */
  | { type: 'mailbox_changed'; bot_id: string }
  /** Play a `.vrma` animation clip on the bot's mounted 3D avatar. */
  | { type: 'bot_avatar_animate'; bot_id: string; animation: string; loop?: boolean }
  | CombineEvent
  | WorkspaceEvent
  | UiStateEvent
  | UsageUpdatedEvent;

export type SystemEventType = SystemEvent['type'];

// ---------------------------------------------------------------------------
// WebSocket protocol
// ---------------------------------------------------------------------------

/** Client → server command, tagged by `command`. */
export type ClientCommand =
  | { command: 'ping' }
  | { command: 'subscribe'; session_id: Uuid | null }
  | WatchCommand
  | { command: 'cancel'; session_id: Uuid }
  | {
      command: 'send_message';
      session_id: Uuid;
      content: string;
      message_id?: Uuid | null;
      model?: string | null;
    }
  | {
      command: 'send_messages';
      session_id: Uuid;
      batch_id: Uuid;
      messages: [Uuid, string][];
      model?: string | null;
    }
  | {
      command: 'answer_question';
      session_id: Uuid;
      message_id: Uuid;
      call_id: string;
      answer: string;
    }
  | {
      command: 'answer_permission';
      session_id: Uuid;
      request_id: string;
      decision: PermissionDecision;
    }
  | { command: 'steer'; session_id: Uuid; steer_id: Uuid; content: string }
  | { command: 'force_steer'; session_id: Uuid; steer_id: Uuid }
  | { command: 'remove_waiting'; session_id: Uuid; message_id: Uuid }
  | { command: 'compact'; session_id: Uuid; model?: string | null }
  | { command: 'set_watchdog_enabled'; session_id: Uuid; enabled: boolean };

export interface PermissionRequestedMessage {
  kind: 'permission_requested';
  request_id: string;
  session_id: Uuid;
  prompt_session_id: Uuid;
  message_id: Uuid;
  call_id: string;
  tool_name: string;
  canonical_target: string;
  suggested_directory: string;
  capability: PermissionCapability;
  /** Full human-readable description (automation and shell approvals). */
  detail?: string | null;
}

/**
 * Server → client message, tagged by `kind`. The `event` variant is a serde
 * newtype around an internally tagged enum, so the SystemEvent fields
 * (including `type`) are flattened next to `kind`.
 */
export type ServerMessage =
  | { kind: 'pong' }
  | { kind: 'subscribed'; session_id: Uuid | null }
  | ({ kind: 'event' } & SystemEvent)
  | { kind: 'error'; message: string }
  | { kind: 'message_accepted'; message_id: Uuid }
  | { kind: 'messages_accepted'; batch_id: Uuid }
  | { kind: 'steer_accepted'; steer_id: Uuid }
  | { kind: 'steer_rejected'; steer_id: Uuid; reason: string }
  | PermissionRequestedMessage
  | WatchingMessage;

export const EMPTY_USAGE: TokenUsage = {
  input_tokens: 0,
  output_tokens: 0,
  reasoning_tokens: 0,
  cache_read_tokens: 0,
  cache_write_tokens: 0,
};

/** `GET /api/v1/relay/devices` row (relay design §6.4). */
export interface RelayDevice {
  id: string;
  name: string;
  platform: string;
  fingerprint: string;
  created_at: string | number;
  last_seen_at: string | number | null;
  /** The calling device. */
  current: boolean;
}

/** Origin of a mention catalog entry (`routes_catalog.rs` `CatalogSource`). */
export type CatalogSource = 'builtin' | 'user' | 'project';

/** `GET /api/skills` entry: an `@name` mention loads this skill. */
export interface SkillEntry {
  name: string;
  description: string;
  source: CatalogSource;
}

/** `GET /api/agents` entry: a profile the agent/subagent tools can run. */
export interface AgentEntry {
  name: string;
  description: string;
  source: CatalogSource;
  model?: string;
  mode?: string;
}

/**
 * `GET /api/sessions/{id}/mcp` entry (`mcp_client::McpServerStatus`). `status`
 * is free text: `connected; discovered N tools`, `unavailable: <error>`,
 * `not started` (configured, not yet discovered), `disabled`,
 * `blocked until this project is trusted; …`, `shadowed by …`.
 */
export interface McpServerStatus {
  name: string;
  source: string;
  status: string;
}

// ---------------------------------------------------------------------------
// Antigravity quota (`GET /api/antigravity/quota`, see the daemon's
// antigravity quota route). Returns `available:false` with an empty `groups`
// when no Antigravity language server is running and there is no cached data.
// Consumers should render nothing when `!available` — this is a nice-to-have
// meter, not an error.
/** Optional provider-supplied notice, promo, perk, or extra-usage note. */
export interface QuotaNote {
  label: string;
  detail?: string | null;
  expiresAt?: Timestamp | null;
  url?: string | null;
}

export interface AntigravityBucket {
  bucketId: string;
  displayName: string;
  description?: string | null;
  /** `weekly`, `5h`, … — used to derive a short row label. */
  window: string;
  /** Fraction of the limit remaining, 0..1. */
  remainingFraction: number;
  resetTime: Timestamp;
  /** Optional multiplier badge (e.g. `"2x"`). */
  multiplier?: string | null;
}

export interface AntigravityGroup {
  displayName: string;
  description?: string | null;
  buckets: AntigravityBucket[];
}

export interface AntigravityQuotaSnapshot {
  available: boolean;
  stale: boolean;
  fetchedAt?: Timestamp | null;
  error: string | null;
  groups: AntigravityGroup[];
  notes?: QuotaNote[];
}
