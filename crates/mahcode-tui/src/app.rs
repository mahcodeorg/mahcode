//! Full-screen terminal application loop.
//!
//! [`App`] coordinates TUI state — the transcript, the input bar, the side
//! panel, active modals, and the double-ESC abort state machine — handles
//! key events and server messages, and renders one frame at a time with
//! Ratatui.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{MessageId, SessionId, SessionStatus, SystemEvent, TokenUsage};

use crate::clipboard::ClipboardCopier;
use crate::{
    MarkdownRenderer, TuiTheme, TuiWsSender, TranscriptItem, WsCommand, WsServerMessage,
};
use crate::modals::{SessionSummary, TuiModal};
use crate::widgets::{
    CommandSuggestionState, InputState, ThinkingState, ToolCardState, TranscriptState,
};

pub(crate) use self::app_modal::detect_context_limit;

/// How many render ticks a transient status hint (for example "✓ Copied to
/// clipboard") stays visible: 90 ticks at 30 FPS is about 3 seconds.
pub(crate) const STATUS_HINT_TTL: u64 = 90;

/// Information about a tracked child subagent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentInfo {
    pub session_id: SessionId,
    pub agent: String,
    pub status: String,
}

/// Information about a completed overseer recipe run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverseerRunInfo {
    pub session_id: SessionId,
    pub recipe: String,
    pub action_taken: String,
    pub duration_ms: u64,
}

/// Which inspection drawer (if any) is open on the right-hand side of the
/// central viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidePanelMode {
    /// No drawer; the transcript uses the full body width.
    #[default]
    None,
    /// Telemetry readout.
    Telemetry,
    /// Subagent inspection (read-only) for the subagent at `index`.
    Subagent(usize),
    /// Overseer run timeline; optional index of the run to inspect.
    Overseer(Option<usize>),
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

/// An assistant turn currently being streamed for the active session.
///
/// Thinking deltas, content deltas, and tool invocations accumulate here
/// until [`SystemEvent::TurnCompleted`] finalizes the item into the
/// transcript.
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

/// A tool invocation tracked while its turn streams.
#[derive(Clone, Debug)]
pub(crate) struct PendingTool {
    pub(crate) call_id: String,
    pub(crate) card: ToolCardState,
}

/// Live view-only state (transcript, streaming turn, and token usage) for a
/// spawned child subagent session.
#[derive(Clone, Debug)]
pub struct SubagentViewState {
    pub transcript: TranscriptState,
    pub(crate) pending_assistant: Option<PendingAssistant>,
    pub token_usage: TokenUsage,
    pub is_running: bool,
}

impl Default for SubagentViewState {
    fn default() -> Self {
        let mut transcript = TranscriptState::default();
        transcript.set_auto_scroll(true);
        Self {
            transcript,
            pending_assistant: None,
            token_usage: TokenUsage::default(),
            is_running: false,
        }
    }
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
    /// Completed overseer recipe runs.
    pub overseer_runs: Vec<OverseerRunInfo>,
    /// The active LLM model, shown in the header chip (`None` renders "—").
    pub active_model: Option<String>,
    /// Zero-based selected row inside the active list-based modal.
    pub modal_selected: usize,
    /// Filter text typed into the active list-based modal.
    pub modal_filter: String,
    /// Live token accounting for the active session, accumulated from
    /// [`SystemEvent::StepProgress`] events streamed by the daemon.
    pub session_token_usage: TokenUsage,
    /// Whether a turn is currently streaming for the active session.
    pub is_running: bool,
    /// Render tick counter used to cycle the running animation gradient.
    pub animation_tick: u64,
    /// Active session title, shown in the telemetry panel header.
    pub session_title: String,
    /// Sessions offered by the sessions modal (live store or demo sessions).
    pub available_sessions: Vec<SessionSummary>,
    /// Current working directory for the bottom status line.
    pub cwd: String,
    /// Current git branch for the bottom status line.
    pub git_branch: String,
    /// Transient status hint shown in the status line, cleared after [`STATUS_HINT_TTL`] ticks.
    pub status_hint: Option<String>,
    /// Ticks remaining before [`App::status_hint`] expires.
    pub status_hint_ttl: u64,
    /// Messages queued while a turn is running; rendered with a `[Queued]` badge.
    pub queued_messages: Vec<QueuedMessage>,
    /// Monotonically increasing id handed to newly queued messages.
    pub queued_next_id: usize,
    /// Hook for copying text to the system clipboard; tests inject a stub.
    pub copy_to_clipboard: ClipboardCopier,
    /// Session id queued for history reload by the CLI event loop after a
    /// selection in the `/sessions` modal.
    pub pending_session_switch: Option<SessionId>,
    /// Session rename queued for persistence to the daemon store.
    pub pending_session_rename: Option<(SessionId, String)>,
    /// Live transcript and token usage per spawned child subagent session.
    pub subagent_views: std::collections::HashMap<SessionId, SubagentViewState>,
    /// The assistant turn currently being streamed for the active session,
    /// if any.
    pub(crate) pending_assistant: Option<PendingAssistant>,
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
            side_panel: SidePanelMode::None,
            active_modal: None,
            abort_state: AbortState::Idle,
            connected: false,
            active_session_id: None,
            subagents: Vec::new(),
            overseer_runs: Vec::new(),
            active_model: Some("main".to_string()),
            modal_selected: 0,
            modal_filter: String::new(),
            session_token_usage: TokenUsage::default(),
            is_running: false,
            animation_tick: 0,
            session_title: "Interactive Session".to_string(),
            available_sessions: Vec::new(),
            cwd: String::new(),
            git_branch: String::new(),
            status_hint: None,
            status_hint_ttl: 0,
            queued_messages: Vec::new(),
            queued_next_id: 0,
            copy_to_clipboard: Box::new(crate::clipboard::copy_to_clipboard),
            pending_session_switch: None,
            pending_session_rename: None,
            subagent_views: std::collections::HashMap::new(),
            pending_assistant: None,
        }
    }
}

impl Clone for App {
    fn clone(&self) -> Self {
        Self {
            theme: self.theme.clone(),
            renderer: MarkdownRenderer::new(),
            transcript: self.transcript.clone(),
            input: self.input.clone(),
            command_suggestions: self.command_suggestions.clone(),
            side_panel: self.side_panel,
            active_modal: self.active_modal.clone(),
            abort_state: self.abort_state,
            connected: self.connected,
            active_session_id: self.active_session_id,
            subagents: self.subagents.clone(),
            overseer_runs: self.overseer_runs.clone(),
            active_model: self.active_model.clone(),
            modal_selected: self.modal_selected,
            modal_filter: self.modal_filter.clone(),
            session_token_usage: self.session_token_usage,
            is_running: self.is_running,
            animation_tick: self.animation_tick,
            session_title: self.session_title.clone(),
            available_sessions: self.available_sessions.clone(),
            cwd: self.cwd.clone(),
            git_branch: self.git_branch.clone(),
            status_hint: self.status_hint.clone(),
            status_hint_ttl: self.status_hint_ttl,
            queued_messages: self.queued_messages.clone(),
            queued_next_id: self.queued_next_id,
            copy_to_clipboard: Box::new(crate::clipboard::copy_to_clipboard),
            pending_session_switch: self.pending_session_switch,
            pending_session_rename: self.pending_session_rename.clone(),
            subagent_views: self.subagent_views.clone(),
            pending_assistant: self.pending_assistant.clone(),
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
            .field("overseer_runs", &self.overseer_runs)
            .field("active_model", &self.active_model)
            .field("modal_selected", &self.modal_selected)
            .field("modal_filter", &self.modal_filter)
            .field("session_token_usage", &self.session_token_usage)
            .field("is_running", &self.is_running)
            .field("animation_tick", &self.animation_tick)
            .field("session_title", &self.session_title)
            .field("available_sessions", &self.available_sessions)
            .field("cwd", &self.cwd)
            .field("git_branch", &self.git_branch)
            .field("status_hint", &self.status_hint)
            .field("status_hint_ttl", &self.status_hint_ttl)
            .field("queued_messages", &self.queued_messages)
            .field("queued_next_id", &self.queued_next_id)
            .field("copy_to_clipboard", &"fn pointer")
            .field("pending_assistant", &self.pending_assistant)
            .finish()
    }
}

// Modal and command-suggestion handling, sliced out to keep app.rs under the
// file-size cap. Same module as `App`, so its methods are callable on `self`.
#[path = "app_modal.rs"]
mod app_modal;

// Queued-message handling (queue, edit, delete, auto-dispatch), sliced out
// to keep app.rs under the file-size cap. Same module as `App`, so its
// methods are callable on `self`.
#[path = "app_queue.rs"]
mod app_queue;

pub use self::app_queue::QueuedMessage;

impl App {
    /// Creates a fresh app with the dark theme, no modal, and the abort
    /// state machine idle.
    pub fn new() -> Self {
        Self::default()
    }

    /// Footer right-hand token metric, e.g. `"33.5K (26%)"`.
    pub(crate) fn token_metric(&self) -> String {
        let total = self.session_token_usage.total();
        let used_k = total as f64 / 1_000.0;
        let limit = self
            .active_model
            .as_deref()
            .or(Some(&self.input.model_label))
            .and_then(detect_context_limit);

        if let Some(limit) = limit {
            let percent = total.saturating_mul(100).checked_div(limit).unwrap_or(0);
            format!("{used_k:.1}K ({percent}%)")
        } else {
            format!("{used_k:.1}K")
        }
    }

    /// Advances one render tick, expiring transient status hints once their
    /// TTL ([`STATUS_HINT_TTL`]) elapses. Called by the CLI event loop on
    /// every [`crate::TuiEvent::Tick`].
    pub fn tick(&mut self) {
        self.input.tick = self.input.tick.wrapping_add(1);
        self.status_hint_ttl = self.status_hint_ttl.saturating_sub(1);
        if self.status_hint_ttl == 0 {
            self.status_hint = None;
        }
    }

    /// Copies the selected transcript message (the last item when nothing is
    /// explicitly selected) to the system clipboard and shows a transient
    /// status hint.
    fn copy_selected_message(&mut self) {
        let Some(item) = self.transcript.selected_message() else {
            return;
        };
        let text = crate::clipboard::item_copy_text(item);
        match (self.copy_to_clipboard)(&text) {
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
        if self.active_modal.is_some() {
            app_modal::handle_modal_key(self, key);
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
                    {
                        app_modal::execute_suggestion(self, suggestion.command);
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
                    self.input.delete_to_beginning();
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
                // A focused queued message is popped back into the input
                // buffer for editing instead of submitting the current buffer.
                if self.pop_focused_queued_into_input() {
                    return;
                }
                if let Some(content) = self.input.submit() {
                    let command = content
                        .split_whitespace()
                        .next()
                        .and_then(|word| word.strip_prefix('/'));
                    let is_slash = content.trim_start().starts_with('/');
                    match command {
                        Some("model") | Some("models") => {
                            self.active_modal = Some(TuiModal::ModelPicker);
                            self.modal_selected = 0;
                            self.modal_filter.clear();
                        }
                        Some("sessions") => {
                            self.active_modal = Some(TuiModal::Sessions);
                            self.modal_selected = 0;
                            self.modal_filter.clear();
                        }
                        Some("new") => {
                            app_modal::start_new_session(self);
                        }
                        Some("overseer") => {
                            self.active_modal = Some(TuiModal::Overseer);
                            self.modal_selected = 0;
                            self.modal_filter.clear();
                        }
                        Some("help") => {
                            self.active_modal = Some(TuiModal::Help);
                        }
                        Some("clear") => {
                            self.transcript.clear();
                        }
                        Some("thinking") | Some("thoughts") => {
                            app_modal::toggle_thinking_expanded(self);
                        }
                        Some("rename") => {
                            let title = content
                                .trim_start_matches('/')
                                .strip_prefix("rename")
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            if title.is_empty() {
                                app_modal::open_rename_modal(self);
                            } else {
                                app_modal::rename_session(self, title);
                            }
                        }
                        Some(_) if is_slash => {
                            self.transcript.push(TranscriptItem::System(format!(
                                "Unknown command '{content}'. Type /help for available commands."
                            )));
                        }
                        _ => {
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
                                    id
                                }
                            };
                            if self.is_running {
                                // A turn is already active: queue the message
                                // instead of interrupting it. It renders at
                                // once with a `[Queued]` badge and is
                                // dispatched when the active turn completes.
                                let id = self.queued_next_id;
                                self.queued_next_id = id.wrapping_add(1);
                                self.queued_messages.push(QueuedMessage {
                                    id,
                                    content: content.clone(),
                                });
                                self.transcript.scroll_to_bottom();
                                self.transcript.push(TranscriptItem::QueuedUser {
                                    text: content,
                                    id,
                                });
                            } else {
                                self.transcript.scroll_to_bottom();
                                self.transcript.push(TranscriptItem::User(content.clone()));
                                ws_sender.send(WsCommand::SendMessage {
                                    session_id,
                                    content,
                                    model: self.active_model.clone(),
                                });
                                self.is_running = true;
                            }
                        }
                    }
                }
            }
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app_modal::open_rename_modal(self);
            }
            KeyCode::Char('c') if self.input.is_empty()
                && self.active_modal.is_none()
                && matches!(self.side_panel, SidePanelMode::None) =>
            {
                // `c` copies the selected transcript message (or the last
                // message when nothing is explicitly selected) to the system
                // clipboard.
                self.copy_selected_message();
            }
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) =>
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
        if self.active_modal.is_none() {
            self.input.insert_str(text);
            app_modal::refresh_suggestions(self);
        }
    }

    /// Handles a terminal mouse event (clicking `+ Thought` to expand/collapse
    /// or scrolling the transcript with the mouse wheel).
    pub fn handle_mouse_event(&mut self, mouse: crossterm::event::MouseEvent) {
        app_modal::handle_mouse_event(self, mouse);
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
        let item = TranscriptItem::Assistant {
            content: String::new(),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        };
        self.transcript.push(item);
        let index = self.transcript.items().len().saturating_sub(1);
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

    /// Incorporates one server message into app state. `ws_sender` is used to
    /// dispatch the next queued message when the active turn completes.
    pub fn handle_server_message(
        &mut self,
        msg: WsServerMessage,
        ws_sender: &TuiWsSender,
    ) {
        match msg {
            WsServerMessage::Subscribed { session_id } => {
                self.connected = true;
                if session_id.is_some() {
                    self.active_session_id = session_id;
                }
            }
            WsServerMessage::Pong => {
                self.connected = true;
            }
            WsServerMessage::Error { .. } => {
                self.connected = false;
            }
            WsServerMessage::Event(event) => {
                // Keep the sessions switcher list updated across all sessions
                // whenever a session is created or renamed.
                app_modal::record_session_meta_event(self, &event);
                if app_modal::handle_subagent_event(self, &event) {
                    return;
                }

                // Events are routed to the active session; a global error
                // (ErrorOccurred with no session) is shown regardless.
                let targeted = match (event_session_id(&event), self.active_session_id) {
                    (Some(id), Some(active)) => id == active,
                    (None, _) => matches!(event, SystemEvent::ErrorOccurred { .. }),
                    _ => false,
                };
                if !targeted {
                    return;
                }

                match event {
                    SystemEvent::ThinkingDelta { message_id, delta, .. } => {
                        let pending = self.ensure_pending(message_id);
                        match &mut pending.thinking {
                            Some(thinking) => thinking.thinking.push_str(&delta),
                            None => pending.thinking = Some(ThinkingState::new(delta)),
                        }
                        self.refresh_pending();
                    }
                    SystemEvent::TokenDelta { message_id, delta, .. } => {
                        if delta.is_empty() {
                            return;
                        }
                        let pending = self.ensure_pending(message_id);
                        // As soon as content tokens stream, the thinking trace
                        // is done: freeze the `+ Thought` timer.
                        pending.thinking = match pending.thinking.take() {
                            Some(thinking) if thinking.is_active => Some(thinking.finish()),
                            other => other,
                        };
                        pending.content.push_str(&delta);
                        self.refresh_pending();
                    }
                    SystemEvent::ToolStarted {
                        message_id,
                        call_id,
                        tool_name,
                        arguments,
                        ..
                    } => {
                        let pending = self.ensure_pending(message_id);
                        // Freeze the thinking timer as soon as tool execution
                        // starts so tool-only steps never keep counting.
                        pending.thinking = match pending.thinking.take() {
                            Some(thinking) if thinking.is_active => Some(thinking.finish()),
                            other => other,
                        };
                        pending.tools.push(PendingTool {
                            call_id,
                            card: ToolCardState {
                                tool_name,
                                arguments: arguments.unwrap_or(serde_json::Value::Null),
                                ..Default::default()
                            },
                        });
                        self.refresh_pending();
                    }
                    SystemEvent::ToolCompleted { call_id, is_error, output, .. } => {
                        if let Some(pending) = &mut self.pending_assistant {
                            if let Some(tool) = pending
                                .tools
                                .iter_mut()
                                .find(|tool| tool.call_id == call_id)
                            {
                                tool.card.is_error = is_error;
                                tool.card.completed = true;
                                if let Some(out) = output {
                                    tool.card.output = Some(out);
                                }
                            }
                            self.refresh_pending();
                        }
                    }
                    SystemEvent::SessionStatusChanged { status, .. } => {
                        if status == SessionStatus::Idle {
                            // Drain the queue before stopping: the next queued
                            // message starts a fresh turn and keeps the app
                            // running.
                            if !self.dispatch_next_queued(ws_sender) {
                                self.is_running = false;
                            }
                        }
                    }
                    SystemEvent::TurnCompleted { .. } => {
                        let Some(pending) = self.pending_assistant.take() else {
                            // No turn to finalize: just drain the queue.
                            if !self.dispatch_next_queued(ws_sender) {
                                self.is_running = false;
                            }
                            return;
                        };
                        let thinking = pending.thinking.map(|thinking| thinking.finish());
                        let item = TranscriptItem::Assistant {
                            content: pending.content,
                            thinking,
                            tools: pending.tools.into_iter().map(|tool| tool.card).collect(),
                            duration: Some(pending.started_at.elapsed()),
                        };

                        self.transcript.replace_at(pending.transcript_index, item);
                        // Stay running while queued messages remain: dispatch
                        // the next one now. Only stop when the queue is
                        // drained.
                        if !self.dispatch_next_queued(ws_sender) {
                            self.is_running = false;
                        }
                    }
                    SystemEvent::ErrorOccurred { message, .. } => {
                        self.is_running = false;
                        self.transcript.push(TranscriptItem::System(format!("Error: {message}")));
                    }
                    SystemEvent::SubagentSpawned {
                        child_session_id,
                        agent,
                        ..
                    } => {
                        app_modal::record_subagent_spawned(self, child_session_id, agent);
                    }
                    SystemEvent::SubagentCompleted {
                        child_session_id,
                        success,
                        ..
                    } => {
                        app_modal::record_subagent_completed(self, child_session_id, success);
                    }
                    SystemEvent::OverseerRunCompleted {
                        session_id,
                        recipe,
                        action_taken,
                        duration_ms,
                    } => {
                        self.overseer_runs.push(OverseerRunInfo {
                            session_id,
                            recipe,
                            action_taken,
                            duration_ms,
                        });
                    }
                    SystemEvent::StepProgress {
                        session_id,
                        token_usage,
                        ..
                    } if Some(session_id) == self.active_session_id => {
                        // Accumulate live token accounting from the runner so
                        // the footer metric and telemetry panel stay current.
                        self.session_token_usage.input_tokens = self
                            .session_token_usage
                            .input_tokens
                            .saturating_add(token_usage.input_tokens);
                        self.session_token_usage.output_tokens = self
                            .session_token_usage
                            .output_tokens
                            .saturating_add(token_usage.output_tokens);
                        self.session_token_usage.reasoning_tokens = self
                            .session_token_usage
                            .reasoning_tokens
                            .saturating_add(token_usage.reasoning_tokens);
                        self.session_token_usage.cache_read_tokens = self
                            .session_token_usage
                            .cache_read_tokens
                            .saturating_add(token_usage.cache_read_tokens);
                        self.session_token_usage.cache_write_tokens = self
                            .session_token_usage
                            .cache_write_tokens
                            .saturating_add(token_usage.cache_write_tokens);
                    }
                    SystemEvent::SessionRenamed { title, .. } => {
                        self.session_title = title;
                    }
                    _ => {}
                }
            }
        }
    }

}

/// The session that `event` is about, if any. Mirrors the server-side
/// routing in `mahcode_server::ws::event_session_id` so the TUI only applies
/// events to its active session.
fn event_session_id(event: &SystemEvent) -> Option<SessionId> {
    match event {
        SystemEvent::TokenDelta { session_id, .. }
        | SystemEvent::ToolStarted { session_id, .. }
        | SystemEvent::ToolCompleted { session_id, .. }
        | SystemEvent::ThinkingDelta { session_id, .. }
        | SystemEvent::StepProgress { session_id, .. }
        | SystemEvent::CompactionCompleted { session_id, .. }
        | SystemEvent::OverseerRunCompleted { session_id, .. }
        | SystemEvent::OverseerActionTaken { session_id, .. }
        | SystemEvent::TurnCompleted { session_id, .. }
        | SystemEvent::SessionIdle { session_id }
        | SystemEvent::SessionRenamed { session_id, .. }
        | SystemEvent::SessionCreated { session_id }
        | SystemEvent::SessionStatusChanged { session_id, .. } => Some(*session_id),
        SystemEvent::SubagentSpawned { parent_session_id, .. }
        | SystemEvent::SubagentCompleted { parent_session_id, .. } => Some(*parent_session_id),
        SystemEvent::ErrorOccurred { session_id, .. } => *session_id,
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod app_tests;

#[cfg(test)]
#[path = "app_sessions_tests.rs"]
mod app_sessions_tests;

#[cfg(test)]
#[path = "app_commands_tests.rs"]
mod app_commands_tests;

#[cfg(test)]
#[path = "app_modals_tests.rs"]
mod app_modals_tests;

#[cfg(test)]
#[path = "app_render_tests.rs"]
mod app_render_tests;

#[cfg(test)]
#[path = "app_clipboard_tests.rs"]
mod app_clipboard_tests;

#[cfg(test)]
#[path = "app_subagent_tests.rs"]
mod app_subagent_tests;

#[cfg(test)]
#[path = "app_queued_tests.rs"]
mod app_queued_tests;
