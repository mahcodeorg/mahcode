// ---------------------------------------------------------------------------
// Domain model types mirroring `mahcode-core` / `mahcode-server` Rust models.
// Serialization wire format matches the Axum REST + WebSocket API exactly.
// ---------------------------------------------------------------------------

export type SessionId = string
export type MessageId = string

/** Role of the author of a Message. Serializes to lowercase JSON strings. */
export enum Role {
  System = "system",
  User = "user",
  Assistant = "assistant",
  Tool = "tool",
}

/** Lifecycle status of a Session. Serializes to snake_case JSON strings. */
export enum SessionStatus {
  Running = "running",
  Idle = "idle",
  Faulted = "faulted",
  Completed = "completed",
}

export interface ToolCall {
  /** Client-generated invocation identifier, echoed in the ToolResult. */
  id: string
  /** Tool name, e.g. "read", "write", "grep", "subagent". */
  name: string
  /** Tool-specific argument payload (serde_json::Value on the server). */
  arguments: unknown
}

export interface ToolResult {
  call_id: string
  output: string
  is_error: boolean
}

export interface TokenUsage {
  input_tokens: number
  output_tokens: number
  reasoning_tokens: number
  cache_read_tokens: number
  cache_write_tokens: number
}

export interface Message {
  id: MessageId
  session_id: SessionId
  role: Role
  content: string
  tool_calls: ToolCall[]
  tool_results: ToolResult[]
  thinking: string | null
  token_usage: TokenUsage | null
  created_at: string // ISO-8601 / RFC3339
}

export interface Project {
  id: string
  path: string
  name: string
  created_at: string
}

export interface Session {
  id: SessionId
  project_id: string
  parent_session_id: SessionId | null
  agent: string
  title: string | null
  status: SessionStatus
  messages: Message[]
  created_at: string
  updated_at: string
}

export interface TranscriptEntry {
  step_index: number
  timestamp: string
  role: Role
  content: string
  thinking: string | null
  tool_calls: ToolCall[]
  token_usage: TokenUsage | null
  duration_ms: number | null
}

export interface OverseerRunRecord {
  id: string
  session_id: SessionId
  recipe: string
  trigger: string
  messages_digested: number
  thinking: string | null
  action_taken: string
  tool_calls: ToolCall[]
  duration_ms: number
  created_at: string
}

export interface ModelInfo {
  provider: string
  status: string
  /** Stable model identifier within the provider. */
  id?: string
  /** Display name for the model picker. */
  name?: string
  /** Context window size in tokens. */
  contextWindow?: number
  /** Whether the model is on the free tier. */
  isFree?: boolean
  /** Currently selected model. */
  isActive?: boolean
  /** User favorited model. */
  isFavorite?: boolean
}

/** Payload delivered to the UI when the `question` tool asks the user for input. */
export interface QuestionPayload {
  id: string
  prompt: string
  options: string[]
  multiSelect: boolean
  writeIn: boolean
}

export interface AgentInfo {
  name: string
}

export type WebProviderStatus = "installing" | "ready" | "unavailable"

export interface WebStatus {
  status: WebProviderStatus
  version?: string | null
  message?: string
}

export interface WebSearchResult {
  title: string
  url: string
  snippet: string
  source_type?: string
  score?: number
  consensus?: string | number
}

export interface WebSearchResponse {
  query: string
  results: WebSearchResult[]
  degraded: boolean
  warnings: string[]
}

export interface WebFetchResponse {
  url: string
  title: string
  content: string
  content_complete: boolean
  read_status: string
  next_offset?: number | null
  warnings: string[]
}

// ---------------------------------------------------------------------------
// WebSocket wire protocol (see `mahcode-server/src/ws.rs`)
// ---------------------------------------------------------------------------

export interface ClientCommand {
  command: "ping" | "subscribe" | "cancel" | "send_message"
  session_id?: SessionId | null
  content?: string
}

export type ServerMessage =
  | { kind: "pong" }
  | { kind: "subscribed"; session_id: SessionId | null }
  | { kind: "event"; event: SystemEvent }
  | { kind: "error"; message: string }

export type SystemEvent =
  | { type: "token_delta"; session_id: SessionId; message_id: MessageId; delta: string }
  | { type: "tool_started"; session_id: SessionId; message_id: MessageId; call_id: string; tool_name: string }
  | { type: "tool_completed"; session_id: SessionId; message_id: MessageId; call_id: string; is_error: boolean }
  | { type: "subagent_spawned"; parent_session_id: SessionId; child_session_id: SessionId; agent: string }
  | { type: "subagent_completed"; parent_session_id: SessionId; child_session_id: SessionId; success: boolean }
  | { type: "session_created"; session_id: SessionId }
  | { type: "session_status_changed"; session_id: SessionId; status: SessionStatus }
  | { type: "error_occurred"; session_id: SessionId | null; message: string }
  | { type: "thinking_delta"; session_id: SessionId; message_id: MessageId; delta: string }
  | { type: "step_progress"; session_id: SessionId; step_index: number; token_usage: TokenUsage; duration_ms: number }
  | { type: "compaction_completed"; session_id: SessionId; original_message_count: number; compacted_message_count: number; tokens_before: number; tokens_after: number }
  | { type: "overseer_run_completed"; session_id: SessionId; recipe: string; action_taken: string; duration_ms: number }
  | { type: "overseer_action_taken"; session_id: SessionId; recipe: string; action: string }
  | { type: "turn_completed"; session_id: SessionId; message_count: number }
  | { type: "session_idle"; session_id: SessionId }
