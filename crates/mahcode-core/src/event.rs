//! Asynchronous system event bus for `mahcode-core`.
//!
//! [`EventBus`] is a thin, typed wrapper around a
//! [`tokio::sync::broadcast`] channel carrying [`SystemEvent`] values.
//! Producers (the session runner, the subagent manager, the provider SSE
//! stream bridge) publish events; consumers (the daemon WebSocket bridge, the
//! TUI client, the hook registry) subscribe and filter on the variants they
//! care about.
//!
//! Broadcast semantics:
//!
//! - Every active receiver observes every published event.
//! - Publishing to a bus without any receiver is an error
//!   ([`EventBusError::NoReceivers`]) rather than a silent drop.
//! - A receiver that falls behind the buffer is notified with
//!   [`tokio::sync::broadcast::error::RecvError::Lagged`] instead of
//!   stalling the publisher.
//!
//! ## Wire format
//!
//! [`SystemEvent`] serializes to JSON with an internally tagged `"type"`
//! discriminator in snake_case, e.g.
//! `{"type":"token_delta","session_id":"...","message_id":"...","delta":"tok"}`.
//! The discriminator is stable for the daemon's WebSocket protocol.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::broadcast;

use crate::model::{MessageId, SessionId, SessionStatus, TokenUsage};
use crate::process::BackgroundProcess;
use crate::summary_progress::{
    CompactionProgressScope, SummaryProgressSnapshot, SummaryProgressTracker,
};

/// A selectable option in an interactive question presented by the agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    /// User-facing choice label.
    pub label: String,
    /// Optional explanation shown beneath the label.
    #[serde(default)]
    pub description: String,
    /// Whether this choice is recommended and selected initially.
    #[serde(default)]
    pub recommended: bool,
}

// ---------------------------------------------------------------------------
// SystemEvent
// ---------------------------------------------------------------------------

/// A model request that failed and is about to be repeated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRetry {
    /// One-based retry number.
    pub attempt: usize,
    pub max_retries: usize,
    pub retry_in_seconds: u64,
    pub error: String,
}

/// One entry of [`SystemEvent::WaitingMessagesChanged`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaitingMessage {
    pub id: MessageId,
    pub content: String,
    /// The running work can be interrupted to deliver it now.
    pub can_force: bool,
    /// That was asked for and has not happened yet.
    pub forcing: bool,
    /// Held until a compaction ends; it runs as a turn of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub after_compaction: bool,
    /// Why this message is held (`"compaction"` or `"quota_reset"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_reason: Option<String>,
    /// RFC3339 UTC timestamp when a quota-held message is eligible to resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_at: Option<String>,
    /// Originating session when sent by another session/bot/automation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_session_id: Option<SessionId>,
    /// Current title of `origin_session_id` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_title: Option<String>,
    /// Delivery channel marker (`"telegram"`, `"mailbox"`, `"automation"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

/// Lifecycle, streaming, and subagent notifications emitted by the harness.
///
/// Events are immutable value objects; every variant carries the identifiers
/// needed by consumers to route the notification back to the originating
/// session, message, or tool invocation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SystemEvent {
    /// The messages sent into a running turn that the agent has not picked up
    /// yet. The whole list, replacing the previous one.
    WaitingMessagesChanged {
        session_id: SessionId,
        messages: Vec<WaitingMessage>,
        /// The entries that just left the list because the agent took them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        taken: Vec<MessageId>,
    },
    /// A streamed fragment of assistant output for a message.
    TokenDelta {
        /// Session the streamed message belongs to.
        session_id: SessionId,
        /// Message the streamed fragment belongs to.
        message_id: MessageId,
        /// Incremental text chunk produced by the model.
        delta: String,
    },
    /// A provider stream attempt failed transiently and the runner will retry
    /// after a short delay. Consumers should discard partial output for this
    /// message and can show the retry attempt and countdown.
    ProviderRetry {
        /// Session the stream belongs to.
        session_id: SessionId,
        /// Message whose partial stream output is being discarded.
        message_id: MessageId,
        /// One-based retry number after the initial provider attempt.
        attempt: usize,
        /// Maximum number of retries configured for this runner.
        max_retries: usize,
        /// Human-readable transient provider error.
        error: String,
        /// Countdown duration before the next attempt, in seconds.
        retry_in_seconds: u64,
    },
    /// The model began generating a tool call whose arguments are still
    /// streaming. Purely informational (not persisted): a `ToolStarted` with
    /// the same `call_id` follows once the call is complete.
    ToolCallPending {
        /// Session owning the invocation.
        session_id: SessionId,
        /// Assistant message requesting the invocation.
        message_id: MessageId,
        /// Provider-assigned invocation identifier.
        call_id: String,
        /// Tool name, e.g. `"edit"`, `"Write"`.
        tool_name: String,
    },
    /// A tool invocation started executing.
    ToolStarted {
        /// Session owning the invocation.
        session_id: SessionId,
        /// Assistant message requesting the invocation.
        message_id: MessageId,
        /// Client-generated invocation identifier, echoed in the result.
        call_id: String,
        /// Tool name, e.g. `"read"`, `"grep"`, `"subagent"`.
        tool_name: String,
        /// Tool call arguments serialized as JSON or raw string.
        #[serde(default)]
        arguments: Option<serde_json::Value>,
    },
    /// A tool invocation finished executing.
    ToolCompleted {
        /// Session owning the invocation.
        session_id: SessionId,
        /// Assistant message requesting the invocation.
        message_id: MessageId,
        /// Client-generated invocation identifier.
        call_id: String,
        /// `true` when the invocation returned an error result.
        is_error: bool,
        /// Tool execution output / result text, if captured.
        #[serde(default)]
        output: Option<String>,
        /// Images returned alongside the tool output (e.g. browser screenshots).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<crate::model::ImageAttachment>,
    },
    /// A child subagent session was spawned from a parent session.
    SubagentSpawned {
        /// Parent (spawning) session.
        parent_session_id: SessionId,
        /// Newly created child session.
        child_session_id: SessionId,
        /// Tool invocation that spawned the child, when available.
        #[serde(default)]
        call_id: Option<String>,
        /// Human-readable child display label (usually the profile name).
        agent: String,
        /// Effective model selected for the child, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
    },
    /// A child subagent session finished.
    SubagentCompleted {
        /// Parent session that spawned the child.
        parent_session_id: SessionId,
        /// Finished child session.
        child_session_id: SessionId,
        /// `true` when the child completed without error.
        success: bool,
        /// Final child report, when available. This is an untrusted report
        /// from the child agent and must be presented/consumed as data.
        #[serde(default)]
        summary: Option<String>,
    },
    /// An assistant tool call is waiting for the user's structured answer.
    QuestionRequested {
        /// Session the question belongs to.
        session_id: SessionId,
        /// Assistant message containing the original question tool call.
        message_id: MessageId,
        /// Tool call id that must receive the answer result.
        call_id: String,
        /// Question shown in the modal.
        question: String,
        /// User-selectable choices.
        options: Vec<QuestionOption>,
        /// Whether multiple choices may be selected.
        multi: bool,
    },
    /// A session was created and is now tracked by the harness.
    SessionCreated {
        /// The newly created session.
        session_id: SessionId,
    },
    /// A workspace was created (for example by a session that asked for a
    /// new workspace). `workspace` is the full workspace record as served by
    /// `GET /api/workspaces/{id}`.
    WorkspaceCreated {
        /// Workspace record JSON.
        workspace: serde_json::Value,
    },
    /// A workspace changed (rename, pin, archive, note, session move, setup
    /// state or newly discovered metadata). Carries the full record.
    WorkspaceUpdated {
        /// Workspace record JSON.
        workspace: serde_json::Value,
    },
    /// A workspace was removed; clients drop it from their tree.
    WorkspaceDeleted {
        /// Removed workspace id.
        workspace_id: String,
        /// Project the workspace belonged to.
        project_id: String,
    },
    /// The synced UI state document changed (`PUT /api/ui-state`).
    UiStateChanged {
        /// New document revision.
        revision: u64,
        /// Full document, when small enough to inline.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<serde_json::Value>,
    },
    /// A provider's usage quota was refreshed or changed.
    UsageUpdated {
        /// Provider identifier (`"claude"`, `"codex"`, `"antigravity"`, `"opencode-go"`).
        provider: String,
    },
    /// A workspace layout changed (`PUT /api/workspaces/{id}/layout`).
    WorkspaceLayoutChanged {
        /// Workspace whose layout changed.
        workspace_id: String,
        /// New layout revision.
        revision: u64,
        /// Full layout, when available.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<serde_json::Value>,
    },
    /// A session was marked read or unread (`POST`/`DELETE /api/sessions/{id}/read`).
    SessionReadChanged {
        /// Session whose read state changed.
        session_id: SessionId,
        /// When the session was last read; `None` after marking it unread.
        last_read_at: Option<chrono::DateTime<chrono::Utc>>,
        /// Unread flag as derived by the server from status and timestamps.
        unread: bool,
    },
    /// A session transitioned between lifecycle statuses.
    SessionStatusChanged {
        /// Session whose status changed.
        session_id: SessionId,
        /// The new status.
        status: SessionStatus,
    },
    /// Current project watchdog enablement and processing state.
    WatchdogStatus {
        /// Root session whose watchdog is reported.
        session_id: SessionId,
        /// Whether the watchdog is effectively active for this session: the
        /// project file is valid and enabled *and* this session opted in.
        enabled: bool,
        /// Whether `.mc/watchdog.md` exists, parses, and enables the project
        /// watchdog, so this session could opt in.
        #[serde(default)]
        available: bool,
        /// Periodic interval in seconds; `None` means stop-only.
        frequency_seconds: Option<u64>,
        /// Whether an evaluation or its follow-up is processing.
        running: bool,
    },
    /// Current compaction configuration for the subscribed session's project.
    ProjectCompactionSettings {
        /// Root session whose project settings are reported.
        session_id: SessionId,
        /// Optional compaction model override; `None` uses the session model.
        model: Option<String>,
        /// Optional absolute automatic-compaction threshold from `.mc/compact.md`.
        context_limit: Option<u64>,
        /// Context window of the active session model, used to show the default threshold.
        session_model_context_window: Option<u64>,
        /// Whether `.mc/compact.md` supplies a custom prompt body.
        custom_prompt: bool,
        /// False when the project file could not be loaded or parsed.
        settings_valid: bool,
    },
    /// A streaming fragment of a watchdog evaluation reasoning trace.
    WatchdogThinkingDelta {
        /// Session being evaluated by the watchdog.
        session_id: SessionId,
        /// Incremental chunk of reasoning text produced by the model.
        delta: String,
    },
    /// A watchdog-authored continuation note persisted to the transcript.
    WatchdogMessage {
        /// Session receiving the note.
        session_id: SessionId,
        /// Persisted message identifier.
        message_id: MessageId,
        /// Note kind such as `follow-up` or `steer`.
        kind: String,
        /// Watchdog-authored content.
        content: String,
    },
    /// An assistant/system message was persisted or replaced in place (e.g. a
    /// structured quota-limit card replacing raw CLI refusal text).
    MessageAdded {
        /// Session owning the message.
        session_id: SessionId,
        /// Persisted message identifier (matches an existing row when replaced).
        message_id: MessageId,
        /// Message role (`"assistant"`, `"user"`, `"system"`).
        role: String,
        /// Full message content.
        content: String,
    },
    /// A recoverable or fatal error was observed.
    ErrorOccurred {
        /// Session the error is associated with, if any.
        session_id: Option<SessionId>,
        /// Human-readable error description.
        message: String,
    },
    /// A streaming fragment of a model reasoning trace for a message.
    ThinkingDelta {
        /// Session the streaming message belongs to.
        session_id: SessionId,
        /// Message the fragment belongs to.
        message_id: MessageId,
        /// Incremental chunk of reasoning text produced by the model.
        delta: String,
    },
    /// Progress marker emitted at the end of a step.
    StepProgress {
        /// Session the step belongs to.
        session_id: SessionId,
        /// Zero-based index of the step within the session run.
        step_index: usize,
        /// Token accounting for the step.
        token_usage: TokenUsage,
        /// Wall-clock duration of the step in milliseconds.
        duration_ms: u64,
    },
    /// Context compaction began for a session.
    CompactionStarted {
        /// Session whose context is being compacted.
        session_id: SessionId,
    },
    /// Context compaction completed for a session: older turns were
    /// synthesized into a `<conversation-checkpoint>` while the recent
    /// tail was preserved verbatim.
    CompactionCompleted {
        /// Session whose context was compacted.
        session_id: SessionId,
        /// Number of messages before compaction.
        original_message_count: usize,
        /// Number of messages after compaction.
        compacted_message_count: usize,
        /// Estimated token count before compaction.
        tokens_before: usize,
        /// Estimated token count after compaction.
        tokens_after: usize,
        /// Optional clean markdown summary text synthesized during compaction.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    /// A Bot Context update began.
    BotContextUpdateStarted {
        /// Backing session of the bot.
        session_id: SessionId,
        /// Bot whose context is updating.
        bot_id: String,
        /// `idle`, `limit` or `manual`.
        trigger: String,
    },
    /// Progress of a running Bot Context update.
    BotContextProgress {
        /// Backing session of the bot.
        session_id: SessionId,
        /// Bot whose context is updating.
        bot_id: String,
        /// `idle`, `limit` or `manual`.
        trigger: String,
        /// `reading`, `extracting`, `verifying`, `saving` or `cleaning`.
        stage: String,
        /// One-based transcript chunk being processed.
        chunk: usize,
        /// Number of chunks in this run.
        chunks: usize,
        /// Set while this stage's model request waits to be repeated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry: Option<ModelRetry>,
        /// The stage's model request is waiting for a free slot.
        #[serde(default)]
        queued: bool,
    },
    /// A Bot Context update ended; always follows its started event.
    BotContextUpdateFinished {
        /// Backing session of the bot.
        session_id: SessionId,
        /// Bot whose context updated.
        bot_id: String,
        /// `idle`, `limit` or `manual`.
        trigger: String,
        /// Whether the whole run succeeded.
        ok: bool,
        /// Items added.
        added: usize,
        /// Items updated or closed.
        updated: usize,
        /// Items archived to stay within budget.
        archived: usize,
        /// Context version after the run.
        version: i64,
        /// Failure reason, if any.
        error: Option<String>,
    },
    /// Bot Context items changed outside an update run.
    BotContextChanged {
        /// Backing session of the bot.
        session_id: SessionId,
        /// Bot whose context changed.
        bot_id: String,
        /// Context version after the change.
        version: i64,
    },
    /// A personal bot's folder access or a request for it changed. Clients
    /// refetch `GET /api/bots/{id}/access`.
    BotAccessChanged {
        /// Backing session of the bot.
        session_id: SessionId,
        /// Bot whose access changed.
        bot_id: String,
    },
    /// A bot's agent mailbox changed: its settings or what a check found.
    /// Clients refetch `GET /api/bots/{id}/mailbox`. It names no session, so
    /// clients that do not know it drop it.
    MailboxChanged {
        /// Bot whose mailbox changed.
        bot_id: String,
    },
    /// A bot triggered an animation clip on its 3D avatar.
    BotAvatarAnimate {
        /// Bot whose 3D avatar should play the animation.
        bot_id: String,
        /// Canonical snake_case clip id (e.g. `jump`, `clapping`, `thinking`).
        animation: String,
        /// Whether the animation should loop until another animation plays.
        #[serde(default)]
        r#loop: bool,
    },
    /// A runner turn completed for a session; the TUI finalizes its animation.
    TurnCompleted {
        /// Session whose turn completed.
        session_id: SessionId,
        /// Wall-clock duration of the turn in milliseconds.
        duration_ms: u64,
    },
    /// A session has been idle with no activity.
    SessionIdle {
        /// Idle session.
        session_id: SessionId,
    },
    /// A session was renamed (lazy-creation background LLM titling or the
    /// `/rename` slash command). Consumers refresh `session_title` and the
    /// sessions-modal list.
    SessionRenamed {
        /// Session whose title changed.
        session_id: SessionId,
        /// New session title.
        title: String,
    },
    /// A session's pin (favorite) or archive metadata changed. Clients
    /// update list ordering and visibility; archived sessions are hidden by
    /// clients, never deleted.
    SessionMetadataChanged {
        /// Session whose metadata changed.
        session_id: SessionId,
        /// When the session was pinned, or `None` when unpinned.
        pinned_at: Option<DateTime<Utc>>,
        /// When the session was archived, or `None` when not archived.
        archived_at: Option<DateTime<Utc>>,
        /// Workspace the session now belongs to, when it moved.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace_id: Option<String>,
    },
    /// A session's selected model changed.
    SessionModelChanged {
        /// Session whose selected model changed.
        session_id: SessionId,
        /// New selected model id, if any.
        #[serde(default)]
        selected_model: Option<String>,
    },
    /// A session was permanently deleted; clients drop it from lists.
    SessionDeleted {
        /// Deleted session.
        session_id: SessionId,
    },
    /// An automation was created, changed (including its next run time) or
    /// deleted. Clients refetch `GET /api/automations`.
    AutomationUpdated {
        /// Automation id (UUID string).
        automation_id: String,
        /// Project the automation belongs to.
        project_id: String,
        /// True when the automation was deleted.
        deleted: bool,
    },
    /// An automation run started or changed status
    /// (`running` | `succeeded` | `failed` | `skipped`).
    AutomationRun {
        /// Automation id (UUID string).
        automation_id: String,
        /// Run id (UUID string).
        run_id: String,
        /// Run status after the change.
        status: String,
        /// Session produced by the run, when one was created.
        session_id: Option<String>,
    },
    /// A background process started (or was discovered) for a session.
    ProcessStarted {
        /// Session that owns the process.
        session_id: SessionId,
        /// Full record as registered.
        process: BackgroundProcess,
    },
    /// New output for a running background process. Throttled to at most
    /// two events per second per process; clients replace their tail.
    ProcessOutput {
        /// Session that owns the process.
        session_id: SessionId,
        /// Process the output belongs to.
        process_id: String,
        /// Last <= 4 KB of the process log (lossy UTF-8).
        tail: String,
    },
    /// A background process reached a terminal status.
    ProcessFinished {
        /// Session that owns the process.
        session_id: SessionId,
        /// Final record.
        process: BackgroundProcess,
    },
    /// A user message was persisted to the session (from any client or MCP).
    /// Clients that did not originate `message_id` append it to their view.
    UserMessageAdded {
        /// Session that received the user message.
        session_id: SessionId,
        /// Persisted message identifier (used by the sender to deduplicate).
        message_id: MessageId,
        /// Full user message text.
        content: String,
        /// Session that originated the message (task or message delivered by
        /// another session); absent for ordinary user input.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin_session_id: Option<SessionId>,
        /// Current title of the originating session, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin_title: Option<String>,
        /// How it arrived when not from a mahcode client, e.g. `"telegram"`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        via: Option<String>,
    },
    /// The Antigravity transcript of a session grew since the last poll: the
    /// followup watcher synced new assistant messages (a self-woken AG reply)
    /// into the history. Clients should refetch messages for the session.
    SessionHistoryChanged {
        /// Session whose history changed.
        session_id: SessionId,
    },
    /// A session began migrating between engines (e.g. summarizing prior turns
    /// and/or starting on the target engine).
    SessionMigrationStarted {
        /// Session being migrated.
        session_id: SessionId,
        /// Display name of the previous engine (e.g. `"Claude Code"`).
        from: String,
        /// Engine key of the previous engine (e.g. `"claude_code"`).
        #[serde(default)]
        from_key: String,
        /// Display name of the target engine (e.g. `"Antigravity"`).
        to: String,
        /// Engine key of the target engine (e.g. `"antigravity"`).
        #[serde(default)]
        to_key: String,
        /// Display label of the target model, if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Migration strategy (`"as_is"`, `"summarize"`, `"fresh"`).
        strategy: String,
        /// Display label of the native model summarizing the conversation, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_model: Option<String>,
        /// Ready-to-render headline describing the migration.
        headline: String,
    },
    /// A session finished migrating between engines (whether it succeeded,
    /// failed, or was cancelled).
    SessionMigrationFinished {
        /// Session that finished migrating.
        session_id: SessionId,
        /// Ready-to-render headline describing the migration.
        headline: String,
        /// Number of messages carried into the target engine.
        carried: usize,
        /// Number of messages omitted because the transcript did not fit.
        omitted: usize,
        /// How the transcript was carried (`"direct"` or `"bridged"`).
        method: String,
    },
    /// A chunk of the in-flight summary text (handoff or engine-migration
    /// summarization) reached the daemon. Consumers stream it as a live preview.
    SessionSummaryProgress {
        /// Session whose summary is being written.
        session_id: SessionId,
        /// Incremental text chunk.
        delta: String,
        /// The chunk belongs to the model's reasoning, not the summary itself.
        #[serde(default)]
        thinking: bool,
        /// Words of the summary written so far; the bus fills this in.
        #[serde(default)]
        words: usize,
    },
    /// A utility model request behind a progress card (compaction, handoff,
    /// migration) failed and is repeated. Not a retry of the session's own
    /// turn, which is [`SystemEvent::ProviderRetry`].
    UtilityRetry {
        /// Session whose card reports the retry.
        session_id: SessionId,
        /// One-based retry number after the first attempt.
        attempt: usize,
        /// Maximum number of retries.
        max_retries: usize,
        /// Wait before the next attempt.
        retry_in_seconds: u64,
        /// Human-readable transient provider error.
        error: String,
        /// Drop the preview text streamed by the failed attempt.
        #[serde(default)]
        discard_preview: bool,
    },
    /// A utility model request behind a progress card is waiting for a free
    /// slot, or stopped waiting. Repeated while the wait lasts.
    UtilityQueued {
        /// Session whose card reports the wait.
        session_id: SessionId,
        /// `false` once the request has its slot.
        waiting: bool,
    },
    /// A session started handing its context over to a fresh session.
    SessionHandoffStarted {
        /// Session being handed off.
        session_id: SessionId,
        /// Model that writes the handoff summary.
        model: String,
        /// Whether the current session is replaced instead of a new one created.
        #[serde(default)]
        override_current: bool,
    },
    /// A session finished handing its context over (successfully or not).
    SessionHandoffFinished {
        /// Session that was handed off.
        session_id: SessionId,
        /// Session that received the summary, when a new one was created.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_session_id: Option<SessionId>,
        /// Failure reason, when the handoff did not complete.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A multi-session combine job was created or changed stage/progress/status.
    SessionCombineUpdated {
        /// Combine job id (UUID string).
        job_id: String,
        /// Project id owning the source and target sessions.
        project_id: String,
        /// Current pipeline stage/status.
        status: String,
        /// Number of source sessions summarized so far.
        completed: usize,
        /// Total number of source sessions.
        total: usize,
        /// Source session ids locked by this job.
        session_ids: Vec<SessionId>,
        /// Created target session id, once committed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_session_id: Option<SessionId>,
        /// Failure reason when paused or failed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A multi-session combine job was cancelled and its source sessions unlocked.
    SessionCombineRemoved {
        /// Combine job id (UUID string).
        job_id: String,
        /// Source session ids that were unlocked.
        session_ids: Vec<SessionId>,
    },
    /// A model request of a combine job failed and is repeated.
    SessionCombineRetry {
        /// Combine job id (UUID string).
        job_id: String,
        /// Source session ids locked by this job.
        session_ids: Vec<SessionId>,
        /// One-based retry number after the first attempt.
        attempt: usize,
        /// Maximum number of retries.
        max_retries: usize,
        /// Wait before the next attempt.
        retry_in_seconds: u64,
        /// Human-readable transient provider error.
        error: String,
    },
    /// Every pending model request of a combine job is waiting for a free
    /// slot, or one of them got it.
    SessionCombineQueued {
        /// Combine job id (UUID string).
        job_id: String,
        /// Source session ids locked by this job.
        session_ids: Vec<SessionId>,
        /// `false` once a request of the job runs.
        waiting: bool,
    },
    /// A long-term memory reflection run started.
    ReflectionStarted {
        /// Reflection run id (UUID string).
        run_id: String,
    },
    /// A long-term memory reflection run finished.
    ReflectionFinished {
        /// Reflection run id (UUID string).
        run_id: String,
        /// Terminal status (`"succeeded"` or `"failed"`).
        status: String,
        /// Number of new memories added.
        added: i64,
        /// Number of existing memories updated/confirmed.
        updated: i64,
        /// Number of existing memories superseded.
        superseded: i64,
        /// Number of sessions inspected during the run.
        sessions_seen: i64,
    },
}

// ---------------------------------------------------------------------------
// EventBusError
// ---------------------------------------------------------------------------

/// Failure modes of [`EventBus`] operations.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum EventBusError {
    /// The event could not be delivered because no receiver was subscribed.
    #[error("failed to broadcast event: no active receivers")]
    NoReceivers,
}

// ---------------------------------------------------------------------------
// EventBus
// ---------------------------------------------------------------------------

/// Broadcast channel carrying [`SystemEvent`] values to any number of
/// subscribers.
///
/// Cheap to clone: every clone is a handle onto the same underlying channel,
/// so producers can hand it to spawned tasks without indirection.
#[derive(Clone, Debug)]
pub struct EventBus {
    sender: broadcast::Sender<SystemEvent>,
    progress: SummaryProgressTracker,
}

impl EventBus {
    /// Buffer depth used by [`EventBus::default`].
    pub const DEFAULT_CAPACITY: usize = 1024;

    /// Create a bus whose channel buffers `capacity` events per receiver.
    ///
    /// A `capacity` of `0` is clamped to `1` because
    /// [`tokio::sync::broadcast::channel`] panics on a zero-sized buffer.
    pub fn new(capacity: usize) -> Self {
        let (sender, _receiver) = broadcast::channel(capacity.max(1));
        Self {
            sender,
            progress: SummaryProgressTracker::default(),
        }
    }

    /// Publish `event` to every active subscriber.
    ///
    /// Returns the number of receivers the event was delivered to, or
    /// [`EventBusError::NoReceivers`] when nobody is subscribed. Lagging
    /// receivers never block the publisher; they observe
    /// [`tokio::sync::broadcast::error::RecvError::Lagged`] on their own
    /// receive side.
    pub fn publish(&self, mut event: SystemEvent) -> Result<usize, EventBusError> {
        self.progress.observe(&mut event);
        self.sender
            .send(event)
            .map_err(|_send_error| EventBusError::NoReceivers)
    }

    /// The compaction, handoff or migration running for `session_id`, if any.
    pub fn summary_progress(&self, session_id: &SessionId) -> Option<SummaryProgressSnapshot> {
        self.progress.snapshot(session_id)
    }

    /// Guard for a compaction that may end without a completion event.
    pub fn compaction_scope(&self, session_id: SessionId) -> CompactionProgressScope {
        CompactionProgressScope::new(self.progress.clone(), session_id)
    }

    /// Register a new subscriber.
    ///
    /// The receiver only observes events published *after* this call.
    pub fn subscribe(&self) -> broadcast::Receiver<SystemEvent> {
        self.sender.subscribe()
    }

    /// Number of currently active receivers.
    pub fn receiver_count(&self) -> usize {
        self.sender.receiver_count()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}

#[cfg(test)]
#[path = "event_tests.rs"]
mod event_tests;

#[cfg(test)]
#[path = "event_serde_tests.rs"]
mod event_serde_tests;
