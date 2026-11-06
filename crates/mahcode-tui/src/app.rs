//! Full-screen terminal application loop.
//!
//! [`App`] owns TUI state, handles events, and renders frames with Ratatui.

use std::sync::Mutex;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use mahcode_core::{MessageId, PermissionDecision, SessionId, TokenUsage};

#[cfg(test)]
use crate::WsServerMessage;
use crate::clipboard::{ClipboardCopier, ClipboardReader};
use crate::modals::{ModelSummary, SessionSummary, TuiModal};
use crate::widgets::{
    CommandSuggestionState, InputState, SkillSuggestion, SkillSuggestionState, ThinkingState,
    ToolCardState, TranscriptState,
};
use crate::{MarkdownRenderer, TranscriptItem, TuiTheme, TuiWsSender, WsCommand};
#[cfg(test)]
use mahcode_core::SessionStatus;

/// Transient status-hint lifetime: about three seconds at 30 FPS.
pub(crate) const STATUS_HINT_TTL: u64 = 90;
const PASTE_PAIR_WINDOW: std::time::Duration = std::time::Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PasteSource {
    Bracketed,
    ClipboardKey,
}

/// Information about a tracked child subagent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentInfo {
    pub session_id: SessionId,
    pub agent: String,
    pub status: String,
}

/// Which inspection drawer is open on the right-hand side of the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidePanelMode {
    /// No drawer; the transcript uses the full body width.
    #[default]
    None,
    /// Telemetry readout.
    Telemetry,
    /// Subagent inspection (read-only) for the subagent at `index`.
    Subagent(usize),
}

/// State of the double-ESC abort workflow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AbortState {
    /// No abort in progress.
    #[default]
    Idle,
    /// First ESC pressed: awaiting a second ESC to confirm.
    Armed,
    /// Second ESC pressed: the run was aborted.
    Aborted,
}

/// Accumulates a streaming assistant turn until [`mahcode_core::SystemEvent::TurnCompleted`].
#[derive(Clone, Debug)]
pub(crate) struct PendingAssistant {
    /// The assistant message being streamed.
    pub(crate) message_id: MessageId,
    /// Streamed text content.
    pub(crate) content: String,
    /// Streamed reasoning trace, once the first delta arrives.
    pub(crate) thinking: Option<ThinkingState>,
    /// Tool invocations announced during this turn.
    pub(crate) tools: Vec<PendingTool>,
    /// Position of this turn's item inside [`TranscriptState::items`].
    pub(crate) transcript_index: usize,
    /// When the first delta of this turn arrived, used to compute the turn
    /// duration shown in the turn footer.
    pub(crate) started_at: Instant,
}

/// Accumulates an active watchdog evaluation in the transcript.
#[derive(Clone, Debug)]
pub(crate) struct PendingWatchdog {
    /// Position of the watchdog card inside [`TranscriptState::items`].
    pub(crate) transcript_index: usize,
    /// When the evaluation started.
    pub(crate) started_at: Instant,
    /// Active thinking state.
    pub(crate) thinking: ThinkingState,
    /// Follow-up or steer message sent by the watchdog, if any.
    pub(crate) message: Option<String>,
    /// Note kind (`follow-up`, `steer`), if any.
    pub(crate) kind: Option<String>,
}

/// Retry notice for a provider request that will be attempted again shortly.
#[derive(Clone, Debug)]
pub(crate) struct ProviderRetryStatus {
    pub(crate) attempt: usize,
    pub(crate) max_retries: usize,
    pub(crate) error: String,
    pub(crate) started_at: Instant,
    pub(crate) retry_in_seconds: u64,
}

impl ProviderRetryStatus {
    /// Remaining whole seconds, rounded up so a positive wait never appears
    /// to have expired early.
    pub(crate) fn seconds_remaining(&self) -> u64 {
        let elapsed = self.started_at.elapsed();
        self.retry_in_seconds.saturating_sub(elapsed.as_secs())
    }

    pub(crate) fn transcript_message(&self) -> String {
        let reason = self.error.lines().next().unwrap_or_default().trim();
        let reason: String = reason.chars().take(36).collect();
        if reason.is_empty() {
            format!(
                "⚠ Connection failed · retry {}/{} in {}s",
                self.attempt,
                self.max_retries,
                self.seconds_remaining()
            )
        } else {
            format!(
                "⚠ Connection failed ({reason}) · retry {}/{} in {}s",
                self.attempt,
                self.max_retries,
                self.seconds_remaining()
            )
        }
    }
}

/// A tool invocation tracked while its turn streams.
#[derive(Clone, Debug)]
pub(crate) struct PendingTool {
    pub(crate) call_id: String,
    pub(crate) card: ToolCardState,
}

/// The full-screen TUI application.
pub struct App {
    /// The active theme.
    pub theme: TuiTheme,
    /// Markdown renderer used for transcript message content.
    pub renderer: MarkdownRenderer,
    /// Transcript viewport state.
    pub transcript: TranscriptState,
    /// Input bar state.
    pub input: InputState,
    /// Floating slash-command suggestions shown above the input bar when the
    /// buffer starts with `/`.
    pub command_suggestions: CommandSuggestionState,
    /// Skill suggestions for the token at the input cursor.
    pub skill_suggestions: SkillSuggestionState,
    /// Effective metadata catalog for the active session's workspace.
    pub available_skills: Vec<SkillSuggestion>,
    /// Effective MCP server list discovered for the active session.
    pub mcp_servers: Vec<crate::telemetry::McpStatusRow>,
    /// Active side panel mode.
    pub side_panel: SidePanelMode,
    /// Modal currently shown over the UI, if any.
    pub active_modal: Option<TuiModal>,
    /// Double-ESC abort state machine.
    pub abort_state: AbortState,
    /// Whether the WebSocket connection to the daemon is up.
    pub connected: bool,
    /// The session targeted by double-ESC cancellation (`None` until a
    /// `Subscribed` message names one).
    pub active_session_id: Option<SessionId>,
    /// Tracked child subagent sessions.
    pub subagents: Vec<SubagentInfo>,
    /// The active LLM model, shown in the header chip (`None` renders "—").
    pub active_model: Option<String>,
    /// Whether `.mc/watchdog.md` enables the workspace watchdog.
    pub watchdog_enabled: bool,
    /// Configured watchdog interval; `None` means reacting-to-stop only.
    pub watchdog_frequency_seconds: Option<u64>,
    /// Whether a watchdog evaluation or its follow-up is active.
    pub watchdog_running: bool,
    /// Configured fallback model used when a session has no saved choice.
    pub configured_default_model: Option<String>,
    /// Session model selection awaiting persistence by the CLI event loop.
    pub pending_model_update: Option<(SessionId, String)>,
    pub pending_new_session_model: Option<String>,
    /// Zero-based selected row inside the active list-based modal.
    pub modal_selected: usize,
    /// Filter text typed into the active list-based modal.
    pub modal_filter: String,
    /// Live token accounting for the active session, accumulated from
    /// [`SystemEvent::StepProgress`] events streamed by the daemon.
    pub session_token_usage: TokenUsage,
    /// Latest provider-reported prompt input count, distinct from the
    /// cumulative session total.
    pub current_prompt_input_tokens: Option<u64>,
    /// Whether a turn is currently streaming for the active session.
    pub is_running: bool,
    pub(crate) remote_only_running: bool,
    /// Visible notice and countdown while a provider retry is scheduled.
    pub(crate) provider_retry: Option<ProviderRetryStatus>,
    /// Render tick counter used to cycle the running animation gradient.
    pub animation_tick: u64,
    /// Active session title, shown in the telemetry panel header.
    pub session_title: String,
    /// Sessions offered by the sessions modal (live store or demo sessions).
    pub available_sessions: Vec<SessionSummary>,
    /// Search text for the persistent project/session sidebar.
    pub sidebar_filter: String,
    /// Whether the persistent sessions sidebar is enabled.
    pub sidebar_visible: bool,
    /// Selected sidebar row, stable across catalog refreshes.
    pub sidebar_selected_session: Option<SessionId>,
    /// Whether keyboard input is currently directed to sidebar search.
    pub sidebar_search_focused: bool,
    /// Whether keyboard navigation and deletion are directed to the session list.
    pub sidebar_list_focused: bool,
    /// First sidebar row currently scrolled past.
    pub sidebar_scroll: usize,
    /// Session id awaiting confirmation in the delete dialog.
    pub pending_delete_confirmation: Option<SessionId>,
    /// Terminal rectangle from the most recently rendered sidebar frame.
    pub(crate) sidebar_area: Mutex<Option<ratatui::layout::Rect>>,
    /// Session id confirmed for asynchronous deletion by the CLI loop.
    pub pending_session_delete: Option<SessionId>,
    /// Models explicitly configured on the connected daemon.
    pub available_models: Vec<ModelSummary>,
    /// Favorited model IDs.
    pub favorite_models: Vec<String>,
    /// Provider awaiting API key or URL entry in a question modal.
    pub pending_integration_provider: Option<String>,
    /// Current working directory for the bottom status line.
    pub cwd: String,
    /// Flag requesting the harness/TUI event loop to cleanly exit.
    pub should_quit: bool,
    /// Current git branch for the bottom status line.
    pub git_branch: String,
    /// Transient status hint shown in the status line, cleared after [`STATUS_HINT_TTL`] ticks.
    pub status_hint: Option<String>,
    /// Ticks remaining before [`App::status_hint`] expires.
    pub status_hint_ttl: u64,
    /// Messages queued while a turn is running; rendered with a `[Queued]` badge.
    pub queued_messages: Vec<QueuedMessage>,
    /// Whether the sessions modal should show only sessions from the current project.
    pub sessions_modal_show_current_project_only: bool,
    /// Monotonically increasing id handed to newly queued messages.
    pub queued_next_id: usize,
    /// Steers awaiting server acceptance or rejection.
    pub(crate) steering_messages: Vec<SteeringMessage>,
    /// Whether the current turn emitted TurnCompleted and awaits its terminal Idle.
    pub(crate) awaiting_terminal_idle: bool,
    /// Hook for copying text to the system clipboard; tests inject a stub.
    pub copy_to_clipboard: ClipboardCopier,
    /// Hook for reading plain text from the system clipboard.
    pub read_from_clipboard: ClipboardReader,
    /// Original left-button press, replayed as a click if no drag follows.
    pub(crate) pending_mouse_down: Option<MouseEvent>,
    /// Recent paste used to collapse terminals that report both a shortcut
    /// key and its bracketed-paste payload as separate events.
    recent_paste: Option<(String, Instant, PasteSource)>,
    /// Session id queued for history reload by the CLI event loop after a
    /// selection in the `/sessions` modal.
    pub pending_session_switch: Option<SessionId>,
    /// The CLI must create a project-bound session after `/new` or the new
    /// session picker row is selected, before accepting a user message.
    pub pending_session_create: bool,
    /// A session's persisted history is being loaded; Enter is held until the
    /// snapshot is applied so it cannot overwrite a newly submitted message.
    pub session_history_loading: bool,
    /// Session rename queued for persistence to the daemon store.
    pub pending_session_rename: Option<(SessionId, String)>,
    /// Request to refresh CLI providers and models dispatched from a slash command.
    pub pending_provider_refresh: bool,
    /// Structured question answer queued for submission by the CLI event loop.
    pub pending_question_answer: Option<String>,
    /// Original session/message/tool-call identity for the active question.
    pub active_question_request: Option<(SessionId, mahcode_core::MessageId, String)>,
    /// Permission decision queued for submission by the CLI event loop.
    pub pending_permission_answer: Option<(SessionId, String, PermissionDecision)>,
    /// Live transcript and token usage per spawned child subagent session.
    pub subagent_views: std::collections::HashMap<SessionId, SubagentViewState>,
    /// Transcript-only compaction markers retained across durable history refreshes.
    pub(crate) compaction_dividers: std::collections::HashMap<SessionId, Vec<(usize, String)>>,
    /// The assistant turn currently being streamed for the active session,
    /// if any.
    pub(crate) pending_assistant: Option<PendingAssistant>,
    /// The watchdog evaluation currently active for the active session, if any.
    pub(crate) pending_watchdog: Option<PendingWatchdog>,
    /// Revision used to reject asynchronous history responses from old views.
    session_view_revision: u64,
    history_input_generation: u64,
    history_request_sequence: u64,
    local_turn_message_id: Option<MessageId>,
    /// In-progress parent views retained while another session is selected.
    session_live_snapshots:
        std::collections::HashMap<SessionId, app_session_snapshots::SessionLiveSnapshot>,
    session_live_snapshot_order: std::collections::VecDeque<SessionId>,
}

impl Default for App {
    fn default() -> Self {
        let mut transcript = TranscriptState::default();
        transcript.set_auto_scroll(true);
        Self {
            theme: TuiTheme::dark(),
            renderer: MarkdownRenderer::new(),
            transcript,
            input: InputState::default(),
            command_suggestions: CommandSuggestionState::default(),
            skill_suggestions: SkillSuggestionState::default(),
            available_skills: Vec::new(),
            mcp_servers: Vec::new(),
            side_panel: SidePanelMode::None,
            active_modal: None,
            abort_state: AbortState::Idle,
            connected: false,
            active_session_id: None,
            subagents: Vec::new(),
            active_model: None,
            watchdog_enabled: false,
            watchdog_frequency_seconds: None,
            watchdog_running: false,
            configured_default_model: None,
            pending_model_update: None,
            pending_new_session_model: None,
            modal_selected: 0,
            modal_filter: String::new(),
            session_token_usage: TokenUsage::default(),
            current_prompt_input_tokens: None,
            is_running: false,
            remote_only_running: false,
            provider_retry: None,
            animation_tick: 0,
            session_title: "Interactive Session".to_string(),
            available_sessions: Vec::new(),
            sidebar_filter: String::new(),
            sidebar_visible: true,
            sidebar_selected_session: None,
            sidebar_search_focused: false,
            sidebar_list_focused: false,
            sidebar_scroll: 0,
            pending_delete_confirmation: None,
            sidebar_area: Mutex::new(None),
            pending_session_delete: None,
            available_models: Vec::new(),
            favorite_models: if cfg!(test) {
                Vec::new()
            } else {
                crate::modals::load_favorite_models()
            },
            pending_integration_provider: None,
            cwd: String::new(),
            should_quit: false,
            git_branch: String::new(),
            status_hint: None,
            status_hint_ttl: 0,
            queued_messages: Vec::new(),
            queued_next_id: 0,
            steering_messages: Vec::new(),
            awaiting_terminal_idle: false,
            copy_to_clipboard: Box::new(crate::clipboard::copy_to_clipboard),
            read_from_clipboard: Box::new(crate::clipboard::read_from_clipboard),
            pending_mouse_down: None,
            recent_paste: None,
            pending_session_switch: None,
            pending_session_create: false,
            session_history_loading: false,
            pending_session_rename: None,
            pending_provider_refresh: false,
            pending_question_answer: None,
            active_question_request: None,
            pending_permission_answer: None,
            subagent_views: std::collections::HashMap::new(),
            compaction_dividers: std::collections::HashMap::new(),
            pending_assistant: None,
            pending_watchdog: None,
            session_view_revision: 0,
            history_input_generation: 0,
            history_request_sequence: 0,
            local_turn_message_id: None,
            session_live_snapshots: std::collections::HashMap::new(),
            session_live_snapshot_order: std::collections::VecDeque::new(),
            sessions_modal_show_current_project_only: false,
        }
    }
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("theme", &self.theme)
            .field("renderer", &"MarkdownRenderer")
            .field("transcript", &self.transcript)
            .field("input", &self.input)
            .field("command_suggestions", &self.command_suggestions)
            .field("side_panel", &self.side_panel)
            .field("active_modal", &self.active_modal)
            .field("abort_state", &self.abort_state)
            .field("connected", &self.connected)
            .field("active_session_id", &self.active_session_id)
            .field("subagents", &self.subagents)
            .field("active_model", &self.active_model)
            .field("modal_selected", &self.modal_selected)
            .field("modal_filter", &self.modal_filter)
            .field("session_token_usage", &self.session_token_usage)
            .field(
                "current_prompt_input_tokens",
                &self.current_prompt_input_tokens,
            )
            .field("is_running", &self.is_running)
            .field("provider_retry", &self.provider_retry)
            .field("animation_tick", &self.animation_tick)
            .field("session_title", &self.session_title)
            .field("available_sessions", &self.available_sessions)
            .field("cwd", &self.cwd)
            .field("git_branch", &self.git_branch)
            .field("status_hint", &self.status_hint)
            .field("status_hint_ttl", &self.status_hint_ttl)
            .field("queued_messages", &self.queued_messages)
            .field("queued_next_id", &self.queued_next_id)
            .field("pending_question_answer", &self.pending_question_answer)
            .field("active_question_request", &self.active_question_request)
            .field("pending_permission_answer", &self.pending_permission_answer)
            .field("copy_to_clipboard", &"fn pointer")
            .field("read_from_clipboard", &"fn pointer")
            .field("pending_assistant", &self.pending_assistant)
            .finish()
    }
}

#[path = "app_sessions_sidebar.rs"]
pub(crate) mod app_sessions_sidebar;

#[path = "app_clone.rs"]
mod app_clone;

#[path = "app_session_snapshots.rs"]
mod app_session_snapshots;

#[path = "app_child_restore.rs"]
mod app_child_restore;
#[path = "app_live_reconcile.rs"]
mod app_live_reconcile;
pub use self::app_child_restore::ChildSummaryMetadata;

// Modal and command-suggestion handling.
#[path = "app_modal.rs"]
mod app_modal;

#[path = "app_subagent_reconcile.rs"]
mod app_subagent_reconcile;

#[path = "app_subagent_hydration.rs"]
mod app_subagent_hydration;
pub use self::app_subagent_hydration::SubagentViewState;

#[path = "app_skills.rs"]
mod app_skills;

// Queued-message handling (queue, edit, delete, auto-dispatch).
#[path = "app_queue.rs"]
mod app_queue;

#[path = "app_events.rs"]
mod app_events;

#[path = "app_mouse.rs"]
mod app_mouse;

use self::app_events::event_session_id;

pub use self::app_queue::QueuedMessage;
pub(crate) use self::app_queue::SteeringMessage;

impl App {
    /// Takes a completed structured question answer for the CLI event loop to
    /// submit over the session WebSocket.
    pub fn take_pending_question_answer(
        &mut self,
    ) -> Option<(SessionId, mahcode_core::MessageId, String, String)> {
        let answer = self.pending_question_answer.take()?;
        let (session_id, message_id, call_id) = self.active_question_request.take()?;
        Some((session_id, message_id, call_id, answer))
    }

    /// Takes the selected decision for the CLI to send to the daemon.
    pub fn take_pending_permission_answer(
        &mut self,
    ) -> Option<(SessionId, String, PermissionDecision)> {
        self.pending_permission_answer.take()
    }

    /// Replace the active workspace's discovered skill catalog and refresh
    /// any suggestion currently shown in the input.
    pub fn set_available_skills(&mut self, skills: Vec<SkillSuggestion>) {
        self.available_skills = skills;
        app_modal::refresh_suggestions(self);
    }

    /// Replace the active workspace's discovered MCP server list.
    pub fn set_mcp_servers(&mut self, servers: Vec<crate::telemetry::McpStatusRow>) {
        self.mcp_servers = servers;
    }

    /// Creates a fresh app with the dark theme, no modal, and the abort
    /// state machine idle.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cumulative provider-reported usage for this session, e.g. `"33.5K session"`.
    pub(crate) fn token_metric(&self) -> String {
        let total = self.session_token_usage.total();
        let used_k = total as f64 / 1_000.0;
        format!("{used_k:.1}K session")
    }

    /// Advances one render tick, expiring transient status hints once their
    /// TTL ([`STATUS_HINT_TTL`]) elapses. Called by the CLI event loop on
    /// every [`crate::TuiEvent::Tick`].
    pub fn tick(&mut self) {
        self.input.tick = self.input.tick.wrapping_add(1);
        if let Some(crate::TuiModal::Question(question)) = self.active_modal.as_mut() {
            question.tick();
        }
        if self.active_session_id.is_none() || self.pending_session_switch.is_some() {
            self.clear_provider_retry();
        } else if let Some(retry) = self.provider_retry.as_ref() {
            self.transcript
                .set_provider_retry_notice(retry.transcript_message());
        }
        self.status_hint_ttl = self.status_hint_ttl.saturating_sub(1);
        if self.status_hint_ttl == 0 {
            self.status_hint = None;
        }
    }

    /// Returns `true` if any visual element in the TUI requires continuous
    /// frame-by-frame animation rendering (running turn, running sessions in
    /// sidebar/catalog, provider retry countdown, or transient status hint).
    pub fn has_active_animation(&self) -> bool {
        self.is_running
            || self.remote_only_running
            || self.provider_retry.is_some()
            || self.status_hint.is_some()
            || self
                .available_sessions
                .iter()
                .any(|session| session.status == "running")
    }

    /// Applies newly refreshed models from the daemon, records them in the app,
    /// and logs a system notice in the transcript.
    pub fn complete_provider_refresh(&mut self, models: Vec<ModelSummary>) {
        let count = models.len();
        self.available_models = models;
        self.transcript.push(TranscriptItem::System(format!(
            "Refreshed {count} CLI models."
        )));
    }

    pub(crate) fn clear_provider_retry(&mut self) {
        self.provider_retry = None;
        self.transcript.clear_provider_retry_notice();
    }

    /// Copies the selected transcript message (the last item when nothing is
    /// explicitly selected) to the system clipboard and shows a transient
    /// status hint.
    fn copy_selected_message(&mut self) {
        let Some(item) = self.transcript.selected_message() else {
            return;
        };
        let text = crate::clipboard::item_copy_text(item);
        self.copy_text_to_clipboard(&text);
    }

    pub(crate) fn copy_text_to_clipboard(&mut self, text: &str) {
        match (self.copy_to_clipboard)(text) {
            Ok(()) => {
                self.status_hint = Some("✓ Copied to clipboard".to_string());
                self.status_hint_ttl = STATUS_HINT_TTL;
            }
            Err(_) => {
                self.status_hint = Some("✗ Failed to copy to clipboard".to_string());
                self.status_hint_ttl = STATUS_HINT_TTL;
            }
        }
    }

    /// Handles one terminal key event, issuing WebSocket commands through `ws_sender`.
    pub fn handle_key_event(&mut self, key: KeyEvent, ws_sender: &TuiWsSender) {
        let paste_shortcut = matches!(key.code, KeyCode::Char('v' | 'V'))
            && key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER);
        let copy_shortcut = (matches!(key.code, KeyCode::Char('c' | 'C'))
            && key.modifiers.contains(KeyModifiers::SUPER))
            || (matches!(key.code, KeyCode::Char('c' | 'C'))
                && key.modifiers.contains(KeyModifiers::CONTROL)
                && key.modifiers.contains(KeyModifiers::SHIFT));
        if !paste_shortcut {
            self.recent_paste = None;
        }
        if paste_shortcut || copy_shortcut {
            if self.active_modal.is_some() || matches!(self.side_panel, SidePanelMode::Subagent(_))
            {
                return;
            }
            if paste_shortcut {
                match (self.read_from_clipboard)() {
                    Ok(text) => self.insert_paste(&text, PasteSource::ClipboardKey),
                    Err(_) => {
                        self.status_hint = Some("✗ Failed to paste from clipboard".to_string());
                        self.status_hint_ttl = STATUS_HINT_TTL;
                    }
                }
            } else if let Some(text) = self.transcript.selected_text() {
                self.copy_text_to_clipboard(&text);
            } else if self.input.is_empty() {
                self.copy_selected_message();
            }
            return;
        }
        if self.active_modal.is_some() {
            app_modal::handle_modal_key(self, key);
            return;
        }
        if app_sessions_sidebar::handle_key(self, key) {
            return;
        }

        if self.is_running && key.code == KeyCode::Enter && self.input.buffer.trim() == "/compact" {
            self.status_hint = Some("Run /compact after generation finishes".to_string());
            self.status_hint_ttl = STATUS_HINT_TTL;
            return;
        }

        if app_skills::handle_skill_suggestion_key(self, key) {
            return;
        }

        // While the floating suggestions popup is open, the arrow keys
        // navigate the list, `Tab` autocompletes the selected command into the
        // input buffer, `Enter` executes it, and `Esc` dismisses the popup and
        // clears the input buffer. Every other key falls through to normal
        // input handling and the suggestions are recomputed afterwards.
        if self.command_suggestions.active {
            match key.code {
                KeyCode::Esc => {
                    self.input.clear();
                    self.command_suggestions = CommandSuggestionState::default();
                    return;
                }
                KeyCode::Enter => {
                    if let Some(suggestion) = self
                        .command_suggestions
                        .matches
                        .get(self.command_suggestions.selected)
                        .cloned()
                    {
                        app_modal::execute_suggestion(self, suggestion.command, ws_sender);
                        return;
                    }
                    // No matches: fall through to the normal Enter handling
                    // below, which surfaces an "unknown command" hint.
                }
                KeyCode::Tab => {
                    if let Some(suggestion) = self
                        .command_suggestions
                        .matches
                        .get(self.command_suggestions.selected)
                    {
                        self.input.buffer = suggestion.command.to_string();
                        self.input.cursor = self.input.buffer.len();
                    }
                    app_modal::refresh_suggestions(self);
                    return;
                }
                KeyCode::Up => {
                    if !self.command_suggestions.matches.is_empty() {
                        self.command_suggestions.selected =
                            self.command_suggestions.selected.saturating_sub(1);
                    }
                    return;
                }
                KeyCode::Down => {
                    if !self.command_suggestions.matches.is_empty() {
                        let last = self.command_suggestions.matches.len().saturating_sub(1);
                        self.command_suggestions.selected =
                            (self.command_suggestions.selected + 1).min(last);
                    }
                    return;
                }
                _ => {}
            }
        }

        // Scroll the transcript with the arrow/page keys unless the
        // suggestions popup is open (arrow keys navigate it there).
        if !self.command_suggestions.active {
            match key.code {
                KeyCode::Up => {
                    // While inspecting a child subagent the input bar is
                    // view-only: pressing `Up` immediately returns to the main
                    // chat session.
                    if matches!(self.side_panel, SidePanelMode::Subagent(_)) {
                        self.side_panel = SidePanelMode::None;
                    } else {
                        self.transcript.scroll_up(3);
                    }
                }
                KeyCode::Down => {
                    self.transcript.scroll_down(3);
                }
                KeyCode::PageUp => {
                    self.transcript.scroll_up(15);
                }
                KeyCode::PageDown => {
                    self.transcript.scroll_down(15);
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Esc => {
                // View-only subagent inspection: `Esc` returns to the main
                // chat session instead of driving the abort machine.
                if matches!(self.side_panel, SidePanelMode::Subagent(_)) {
                    self.side_panel = SidePanelMode::None;
                    return;
                }
                if self.is_running {
                    // Cancel the in-flight turn and stop the running
                    // animation immediately.
                    if let Some(session_id) = self.active_session_id {
                        ws_sender.send(crate::WsCommand::Cancel { session_id });
                    }
                    self.is_running = false;
                    self.abort_state = AbortState::Idle;
                    self.steering_messages.clear();
                    self.queued_messages.clear();
                    self.awaiting_terminal_idle = false;
                } else {
                    self.abort_state = AbortState::Idle;
                }
            }
            KeyCode::Tab => {
                // View-only subagent inspection: `Tab` returns to the main
                // chat session instead of toggling the side panel.
                if matches!(self.side_panel, SidePanelMode::Subagent(_)) {
                    self.side_panel = SidePanelMode::None;
                } else {
                    self.side_panel = match self.side_panel {
                        SidePanelMode::None => SidePanelMode::Telemetry,
                        _ => SidePanelMode::None,
                    };
                }
            }
            KeyCode::Backspace => {
                if matches!(self.side_panel, SidePanelMode::Subagent(_)) {
                    return; // view-only: editing the input bar is disabled
                }
                // A focused queued message is cancelled instead of editing
                // the input buffer.
                if self.delete_focused_queued() {
                    return;
                }
                if key.modifiers.contains(KeyModifiers::SUPER) {
                    self.input.delete_line();
                } else if key.modifiers.contains(KeyModifiers::ALT) {
                    self.input.delete_word_left();
                } else {
                    self.input.backspace();
                }
            }
            KeyCode::Enter => {
                if matches!(self.side_panel, SidePanelMode::Subagent(_)) {
                    return; // view-only: sending messages to the child session is disabled
                }
                if self.session_history_loading {
                    self.status_hint =
                        Some("Loading session history; try sending again shortly".to_string());
                    self.status_hint_ttl = STATUS_HINT_TTL;
                    return;
                }
                if self.pending_session_create {
                    self.status_hint = Some("Creating a session for this project".to_string());
                    self.status_hint_ttl = STATUS_HINT_TTL;
                    return;
                }
                if self.is_running && self.input.buffer.trim() == "/compact" {
                    self.status_hint = Some("Run /compact after generation finishes".to_string());
                    self.status_hint_ttl = STATUS_HINT_TTL;
                    return;
                }
                // A focused queued message is popped back into the input
                // buffer for editing instead of submitting the current buffer.
                if self.pop_focused_queued_into_input() {
                    return;
                }
                if let Some(content) = self.input.submit() {
                    if !app_modal::handle_slash_command(self, &content, ws_sender) {
                        let session_id = match self.active_session_id {
                            Some(id) => id,
                            None => {
                                // No active session yet (e.g. "+ New
                                // session" was just selected): allocate a
                                // fresh session id optimistically so the
                                // server lazily creates the session on the
                                // first message.
                                let id = SessionId::new();
                                self.active_session_id = Some(id);
                                if let Some(model_id) = self.pending_new_session_model.take() {
                                    self.pending_model_update = Some((id, model_id));
                                }
                                id
                            }
                        };
                        if self.is_running {
                            // Deliver new input to the active turn at its next safe boundary.
                            self.advance_history_input_generation();
                            let steer_id = MessageId::new();
                            self.transcript.scroll_to_bottom();
                            self.transcript.push(TranscriptItem::SteeringUser {
                                text: content.clone(),
                                id: steer_id,
                                accepted: false,
                            });
                            self.steering_messages.push(SteeringMessage {
                                id: steer_id,
                                content: content.clone(),
                                session_id,
                            });
                            ws_sender.send(WsCommand::Steer {
                                session_id,
                                steer_id,
                                content,
                            });
                        } else {
                            self.transcript.scroll_to_bottom();
                            self.transcript.push(TranscriptItem::User(content.clone()));
                            let message_id = MessageId::new();
                            self.local_turn_message_id = Some(message_id);
                            ws_sender.send(WsCommand::SendMessage {
                                session_id,
                                content,
                                message_id: Some(message_id),
                                model: self.active_model.clone(),
                            });
                            self.mark_local_parent_turn();
                            self.is_running = true;
                        }
                    }
                }
            }
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app_modal::open_rename_modal(self);
            }
            KeyCode::Char(c)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                if matches!(self.side_panel, SidePanelMode::Subagent(_)) {
                    return; // view-only: cannot type into the child session
                }
                // `e` pops a focused queued message back into the input
                // buffer for editing; `x` cancels it.
                if c == 'e' && self.pop_focused_queued_into_input() {
                    return;
                }
                if c == 'x' && self.delete_focused_queued() {
                    return;
                }
                self.input.insert_char(c);
            }
            _ => {
                let _ = app_modal::handle_input_navigation_key(self, key);
            }
        }

        app_modal::refresh_suggestions(self);
    }

    /// Handles a bracketed-paste event from the terminal: inserts `text` into
    /// the input bar when no modal is active. Bracketed paste (together with
    /// removing mouse capture) restores native OS text selection and Cmd+C in
    /// Terminal/iTerm2.
    pub fn handle_paste(&mut self, text: &str) {
        if self.active_modal.is_none() && !matches!(self.side_panel, SidePanelMode::Subagent(_)) {
            self.insert_paste(text, PasteSource::Bracketed);
        }
    }

    fn insert_paste(&mut self, text: &str, source: PasteSource) {
        let paired = self
            .recent_paste
            .as_ref()
            .is_some_and(|(previous, at, previous_source)| {
                *previous_source != source && previous == text && at.elapsed() <= PASTE_PAIR_WINDOW
            });
        if paired {
            self.recent_paste = None;
            return;
        }
        self.input.insert_paste(text);
        app_modal::refresh_suggestions(self);
        self.recent_paste = Some((text.to_string(), Instant::now(), source));
    }

    /// Handles a terminal mouse event (clicking `+ Thought` to expand/collapse
    /// or scrolling the transcript with the mouse wheel).
    pub fn handle_mouse_event(&mut self, mouse: crossterm::event::MouseEvent) {
        self.recent_paste = None;
        if self.active_modal.is_none() {
            match mouse.kind {
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left)
                    if app_sessions_sidebar::handle_mouse(self, mouse.column, mouse.row) =>
                {
                    return;
                }
                crossterm::event::MouseEventKind::ScrollUp
                    if app_sessions_sidebar::contains(self, mouse.column, mouse.row) =>
                {
                    app_sessions_sidebar::scroll(self, true);
                    return;
                }
                crossterm::event::MouseEventKind::ScrollDown
                    if app_sessions_sidebar::contains(self, mouse.column, mouse.row) =>
                {
                    app_sessions_sidebar::scroll(self, false);
                    return;
                }
                _ => {}
            }
        }
        app_mouse::handle_mouse_event(self, mouse);
    }

    /// Applies the result of a confirmed session deletion.
    pub fn complete_session_delete(&mut self, id: SessionId, result: Result<(), String>) {
        app_sessions_sidebar::complete_session_delete(self, id, result);
    }

    /// Returns the in-progress assistant turn for `message_id`, creating it
    /// (and its transcript row) on first sight.
    fn ensure_pending(&mut self, message_id: MessageId) -> &mut PendingAssistant {
        if self
            .pending_assistant
            .as_mut()
            .is_some_and(|pending| pending.message_id == message_id)
        {
            return self
                .pending_assistant
                .as_mut()
                .expect("pending assistant presence was just checked");
        }
        // Finalize any previous step's active thinking timer before starting
        // a new step so multi-step turns never leave an old `+ Thought` row
        // counting forever.
        if let Some(prev) = self.pending_assistant.as_mut() {
            if let Some(thinking) = prev.thinking.take() {
                prev.thinking = Some(thinking.finish());
            }
            self.refresh_pending();
        }
        let index = self.transcript.push(TranscriptItem::Assistant {
            content: String::new(),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        });
        self.pending_assistant = Some(PendingAssistant {
            message_id,
            content: String::new(),
            thinking: None,
            tools: Vec::new(),
            transcript_index: index,
            started_at: Instant::now(),
        });
        self.pending_assistant
            .as_mut()
            .expect("pending assistant was just created")
    }

    /// Re-renders the in-progress assistant turn at its transcript position.
    fn refresh_pending(&mut self) {
        let Some(pending) = self.pending_assistant.as_ref() else {
            return;
        };
        let item = TranscriptItem::Assistant {
            content: pending.content.clone(),
            thinking: pending.thinking.clone(),
            tools: pending.tools.iter().map(|tool| tool.card.clone()).collect(),
            duration: None,
        };
        self.transcript.replace_at(pending.transcript_index, item);
    }
}

#[cfg(test)]
include!("app_test_modules.rs");

#[path = "app_compaction_dividers.rs"]
mod compaction_dividers;
