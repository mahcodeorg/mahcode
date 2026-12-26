// Transcript view-model for one session, shared by the reducer, hydration,
// and the React components that render it.

import type { WaitingMessage } from '../api/types';
import {
  EMPTY_USAGE,
  type ActiveHandoff,
  type ActiveMigration,
  type PermissionRequestedMessage,
  type QuestionOption,
  type TokenUsage,
} from '../api/types';

import type { SummaryProgress } from './summaryProgress';
export type ChildStatus = 'running' | 'completed' | 'failed' | 'unknown';

export interface ChildLink {
  sessionId: string;
  agent?: string;
  model?: string;
  status: ChildStatus;
  summary?: string;
  /** Wall-clock spawn / completion times seen live (ms since epoch). */
  startedAt?: number;
  endedAt?: number;
  /** Persisted tool-call duration (history), used when live times are unknown. */
  durationMs?: number;
}

export interface ToolCard {
  callId: string;
  name: string;
  args: unknown;
  output: string | null;
  isError: boolean;
  completed: boolean;
  /** Closed by the end of its turn while still running, so it never reported
   * a result. Rendered as "interrupted", neither success nor failure. */
  interrupted?: boolean;
  /** Set with `interrupted` when the user's steer ended the call (`steering.ts`):
   * `skipped` never ran, `interrupted` was cancelled while running. */
  steered?: 'skipped' | 'interrupted';
  child?: ChildLink;
  /** Wall-clock time the call started executing, when seen live (ms). */
  startedAt?: number;
  /** When history recorded a message-sending call (ms); for its mail card. */
  calledAt?: number;
}

export type Delivery = 'sending' | 'steering' | 'queued';

export interface UserItem {
  kind: 'user';
  key: string;
  text: string;
  /** Present while the message is not yet durably accepted by the daemon. */
  delivery?: Delivery;
  /** Shown from the daemon's waiting list: another client, or before a reload. */
  mirrored?: boolean;
  /** Waits in the daemon for a compaction to finish. */
  held?: boolean;
  /** ISO timestamp from persisted MessageRecord (or live origin event). */
  createdAt?: string;
  /** Sending session id when delivered by another session. */
  originSessionId?: string;
  /** Sending session title when available. */
  originTitle?: string;
  /** Sent from Telegram. */
  via?: 'telegram' | 'mailbox';
}

/** A message sent into a running turn that the agent has not picked up yet. */
export function isWaiting(item: TranscriptItem): boolean {
  return item.kind === 'user' && (item.delivery === 'steering' || Boolean(item.held));
}

export interface AssistantItem {
  kind: 'assistant';
  key: string;
  messageId: string;
  content: string;
  thinking: string | null;
  thinkingDone: boolean;
  tools: ToolCard[];
  streaming: boolean;
  startedAt: number | null;
  durationMs: number | null;
}

export type NoticeTone = 'error' | 'info' | 'compaction' | 'watchdog';

export interface NoticeItem {
  kind: 'notice';
  key: string;
  tone: NoticeTone;
  text: string;
  /** Render `text` as markdown (compaction summaries, watchdog notes). */
  markdown?: boolean;
  label?: string;
}

export type TranscriptItem = UserItem | AssistantItem | NoticeItem;

export interface RetryNotice {
  attempt: number;
  maxRetries: number;
  error: string;
  retryInSeconds: number;
  at: number;
}

/**
 * What the model is doing between visible transcript changes, tracked for the
 * live activity line. Running tools are read from the tool cards instead.
 */
export type StreamPhase =
  /** Waiting for the model's next output (after a send or a tool result). */
  | { kind: 'model'; since: number }
  | { kind: 'thinking'; since: number }
  | { kind: 'writing'; since: number }
  /** A tool call is being generated (`tool_call_pending`), arguments not yet complete. */
  | { kind: 'preparing'; since: number; callId: string; tool: string }
  | { kind: 'compacting'; since: number };

export interface PendingQuestion {
  messageId: string;
  callId: string;
  question: string;
  options: QuestionOption[];
  multi: boolean;
}

export interface SessionViewState {
  sessionId: string | null;
  loaded: boolean;
  items: TranscriptItem[];
  /** Index into `items` of the assistant step currently streaming. */
  pendingIndex: number | null;
  running: boolean;
  turnStartedAt: number | null;
  retry: RetryNotice | null;
  question: PendingQuestion | null;
  permissions: PermissionRequestedMessage[];
  usage: TokenUsage;
  /** Prompt size of the latest step: the best proxy for current context use. */
  lastInputTokens: number | null;
  /** Context window the engine reported with the latest usage, when it did. */
  lastContextWindow: number | null;
  title: string | null;
  /** Set for subagent child sessions, which are view-only. */
  parentSessionId: string | null;
  subagents: Record<string, ChildLink>;
  /** The daemon's list of messages the running turn has not picked up yet. */
  waiting: WaitingMessage[];
  compacting: boolean;
  /** When the running compaction started or was first seen here (ms). */
  compactingSince: number | null;
  /** Current stream phase while a turn runs (see `session/activity.ts`). */
  phase: StreamPhase | null;
  /** Time of the latest event routed to this session (ms), for quiet detection. */
  lastEventAt: number | null;
  /** Monotonic counter for deterministic notice keys. */
  seq: number;
  /** Whether older messages exist on the server before `oldestMessageId`. */
  hasMoreHistory: boolean;
  /** Oldest loaded message id used as the `before` cursor for scrollback. */
  oldestMessageId: string | null;
  /** Messages hidden by `/clear`: a later re-fetch must not bring them back. */
  clearedIds?: string[];
  /** Newest compaction row seen in fetched history: a later one means a compaction finished. */
  compactionMarker?: string;
  /** Active cross-engine migration on the daemon, if one is in flight. */
  migration: ActiveMigration | null;
  /** Active session handoff on the daemon, if one is in flight. */
  handoff: ActiveHandoff | null;
  /** When the running handoff and migration started (ms). */
  handoffSince: number | null;
  migrationSince: number | null;
  /** Stage of the summary being written (compaction, handoff or migration). */
  summaryProgress: SummaryProgress | null;
}

export function initialSessionState(sessionId: string | null = null): SessionViewState {
  return {
    sessionId,
    loaded: false,
    items: [],
    pendingIndex: null,
    running: false,
    turnStartedAt: null,
    retry: null,
    question: null,
    permissions: [],
    usage: { ...EMPTY_USAGE },
    lastInputTokens: null,
    lastContextWindow: null,
    title: null,
    parentSessionId: null,
    subagents: {},
    waiting: [],
    compacting: false,
    compactingSince: null,
    phase: null,
    lastEventAt: null,
    seq: 0,
    hasMoreHistory: false,
    oldestMessageId: null,
    migration: null,
    handoff: null,
    handoffSince: null,
    migrationSince: null,
    summaryProgress: null,
  };
}

export function addUsage(total: TokenUsage, step: TokenUsage): TokenUsage {
  return {
    input_tokens: total.input_tokens + step.input_tokens,
    output_tokens: total.output_tokens + step.output_tokens,
    reasoning_tokens: total.reasoning_tokens + step.reasoning_tokens,
    cache_read_tokens: total.cache_read_tokens + step.cache_read_tokens,
    cache_write_tokens: total.cache_write_tokens + step.cache_write_tokens,
  };
}

export const SUBAGENT_TOOLS = new Set([
  'subagent',
  'spawn_agent',
  'invoke_subagent',
  'Agent',
  'Task',
]);

/** Child id from a background `subagent`/`spawn_agent` or Antigravity/Claude subagent result. */
export function backgroundChildId(toolName: string, output: string | null | undefined): string | null {
  if (!SUBAGENT_TOOLS.has(toolName) || !output) return null;
  try {
    const parsed = JSON.parse(output) as Record<string, unknown>;
    if (parsed.status === 'spawned' && parsed.mode === 'background' && typeof parsed.child_session_id === 'string') {
      return parsed.child_session_id;
    }
    if (typeof parsed.child_session_id === 'string') {
      return parsed.child_session_id;
    }
    if (typeof parsed.conversationId === 'string') {
      return parsed.conversationId;
    }
  } catch {
    /* try matching embedded JSON or UUID */
  }
  const convMatch = /"conversationId":\s*"([^"]+)"/.exec(output);
  if (convMatch?.[1]) return convMatch[1];
  const childMatch = /"child_session_id":\s*"([^"]+)"/.exec(output);
  if (childMatch?.[1]) return childMatch[1];
  const uuidMatch = /([a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12})/i.exec(output);
  if (uuidMatch?.[1]) return uuidMatch[1];
  return null;
}
