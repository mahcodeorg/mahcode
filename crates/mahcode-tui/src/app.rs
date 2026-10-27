//! Full-screen terminal application loop.
//!
//! [`App`] coordinates TUI state — the transcript, the input bar, the side
//! panel, active modals, and the double-ESC abort state machine — handles
//! key events and server messages, and renders one frame at a time with
//! Ratatui.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{MessageId, SessionId, SessionStatus, SystemEvent, TokenUsage};

use crate::{
    MarkdownRenderer, TuiTheme, TuiWsSender, TranscriptItem, WsCommand, WsServerMessage,
};
use crate::modals::{
    modal_row_count, modal_rows, sessions_rows, NEW_SESSION_LABEL, QuestionState, SessionSummary,
    TuiModal,
};
use crate::widgets::{
    CommandSuggestionState, COMMAND_CATALOG, filter_commands, InputState, ThinkingState,
    ToolCardState, TranscriptState,
};

/// Context window size used for telemetry percentages and gauges.
pub(crate) const CONTEXT_TOKEN_LIMIT: u64 = 128_000;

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
struct PendingAssistant {
    /// The assistant message being streamed.
    message_id: MessageId,
    /// Streamed text content.
    content: String,
    /// Streamed reasoning trace, once the first delta arrives.
    thinking: Option<ThinkingState>,
    /// Tool invocations announced during this turn.
    tools: Vec<PendingTool>,
    /// Position of this turn's item inside [`TranscriptState::items`].
    transcript_index: usize,
    /// When the first delta of this turn arrived, used to compute the turn
    /// duration shown in the turn footer.
    started_at: Instant,
}

/// A tool invocation tracked while its turn streams.
#[derive(Clone, Debug)]
struct PendingTool {
    call_id: String,
    card: ToolCardState,
}

/// The full-screen TUI application.
pub struct App {
    /// The active theme.
    pub theme: TuiTheme,
    /// Markdown renderer used for transcript message content.
    ///
    /// Skipped in `Debug` and rebuilt (cheaply) in `Clone` because
    /// [`MarkdownRenderer`] is neither `Clone` nor `Debug`.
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
    /// Whether a turn is currently streaming for the active session. While
    /// `true` the OpenCode running animation shows at the bottom of the
    /// transcript.
    pub is_running: bool,
    /// Render tick counter, incremented on every tick while `is_running`,
    /// used to cycle the running animation gradient.
    pub animation_tick: u64,
    /// Active session title, shown in the telemetry panel header.
    pub session_title: String,
    /// Sessions offered by the sessions modal: the live session store when
    /// available, otherwise the demo sessions. Wired from the CLI on
    /// startup (`GET /api/sessions`).
    pub available_sessions: Vec<SessionSummary>,
    /// Current working directory for the bottom status line.
    pub cwd: String,
    /// Current git branch for the bottom status line.
    pub git_branch: String,
    /// The assistant turn currently being streamed for the active session,
    /// if any.
    pending_assistant: Option<PendingAssistant>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            theme: TuiTheme::dark(),
            renderer: MarkdownRenderer::new(),
            transcript: TranscriptState::default(),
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
            .field("pending_assistant", &self.pending_assistant)
            .finish()
    }
}

impl App {
    /// Creates a fresh app with the dark theme, no modal, and the abort
    /// state machine idle.
    pub fn new() -> Self {
        Self::default()
    }

    /// Footer right-hand token metric, e.g. `"33.5K (26%)"` or `"0.0K (0%)"`.
    ///
    /// Computed dynamically from [`App::session_token_usage`]: total billable
    /// tokens (input + output) as a kilo value, plus the percent of the
    /// `CONTEXT_TOKEN_LIMIT` context window consumed.
    pub(crate) fn token_metric(&self) -> String {
        let total = self.session_token_usage.total();
        let used_k = total as f64 / 1_000.0;
        let percent = total
            .saturating_mul(100)
            .checked_div(CONTEXT_TOKEN_LIMIT)
            .unwrap_or(0);
        format!("{used_k:.1}K ({percent}%)")
    }

    /// Handles one terminal key event, mutating app state and issuing
    /// WebSocket commands through `ws_sender`.
    ///
    /// While a modal is open, keys are consumed by the modal: `ESC` closes
    /// it and a question modal accepts write-in input. Otherwise `ESC` drives
    /// the double-ESC abort workflow ([`AbortState`]).
    pub fn handle_key_event(&mut self, key: KeyEvent, ws_sender: &TuiWsSender) {
        if self.active_modal.is_some() {
            self.handle_modal_key(key);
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
                        self.execute_suggestion(suggestion.command);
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
                    self.refresh_suggestions();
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
                    self.transcript.scroll_up(3);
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
                if self.is_running {
                    // Cancel the in-flight turn and stop the running
                    // animation immediately.
                    if let Some(session_id) = self.active_session_id {
                        ws_sender.send(crate::WsCommand::Cancel { session_id });
                    }
                    self.is_running = false;
                    self.abort_state = AbortState::Idle;
                } else {
                    match self.abort_state {
                        AbortState::Idle => self.abort_state = AbortState::Armed,
                        AbortState::Armed => {
                            self.abort_state = AbortState::Aborted;
                            if let Some(session_id) = self.active_session_id {
                                ws_sender.send(crate::WsCommand::Cancel { session_id });
                            }
                        }
                        AbortState::Aborted => self.abort_state = AbortState::Idle,
                    }
                }
            }
            KeyCode::Char('?') => {
                self.active_modal = Some(TuiModal::Help);
            }
            KeyCode::Tab => {
                self.side_panel = match self.side_panel {
                    SidePanelMode::None => SidePanelMode::Telemetry,
                    _ => SidePanelMode::None,
                };
            }
            KeyCode::Backspace => {
                self.input.backspace();
            }
            KeyCode::Enter => {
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
                        Some("rename") => {
                            let title = content
                                .trim_start_matches('/')
                                .strip_prefix("rename")
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            if !title.is_empty() {
                                self.rename_session(title);
                            }
                        }
                        Some(_) if is_slash => {
                            self.transcript.push(TranscriptItem::System(format!(
                                "Unknown command '{content}'. Type /help for available commands."
                            )));
                        }
                        _ => {
                            self.transcript.push(TranscriptItem::User(content.clone()));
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
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                // Open a prompt to rename the active session, prefilled with
                // the current title so the user can edit it in place.
                let mut question =
                    QuestionState::single("Rename session", "New title:", vec![]);
                question.buffer = self.session_title.clone();
                question.cursor = question.buffer.len();
                self.active_modal = Some(TuiModal::Question(question));
            }
            KeyCode::Char(c) => {
                self.input.insert_char(c);
            }
            _ => {}
        }

        self.refresh_suggestions();
    }

    /// Handles a bracketed-paste event from the terminal: inserts `text` into
    /// the input bar when no modal is active. Bracketed paste (together with
    /// removing mouse capture) restores native OS text selection and Cmd+C in
    /// Terminal/iTerm2.
    pub fn handle_paste(&mut self, text: &str) {
        if self.active_modal.is_none() {
            self.input.insert_str(text);
            self.refresh_suggestions();
        }
    }

    /// Routes keys to the active modal: `ESC` closes it, arrow keys navigate
    /// the modal's list, `Enter` confirms a selection, and any other modal
    /// types their characters into the modal's filter (a question modal
    /// types into its write-in buffer instead).
    fn handle_modal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.active_modal = None;
                self.modal_selected = 0;
                self.modal_filter.clear();
            }
            KeyCode::Up => {
                let len = modal_row_count(
                    self.active_modal.as_ref().expect("handle_modal_key is only called with a modal open"),
                    &self.modal_filter,
                    &self.available_sessions,
                );
                let max = len.saturating_sub(1);
                self.modal_selected = self.modal_selected.saturating_sub(1).min(max);
            }
            KeyCode::Down => {
                let len = modal_row_count(
                    self.active_modal.as_ref().expect("handle_modal_key is only called with a modal open"),
                    &self.modal_filter,
                    &self.available_sessions,
                );
                let max = len.saturating_sub(1);
                self.modal_selected = (self.modal_selected + 1).min(max);
            }
            KeyCode::Enter => {
                match self.active_modal {
                    Some(TuiModal::ModelPicker) => {
                        let rows = modal_rows(&TuiModal::ModelPicker, &self.modal_filter, &self.available_sessions);
                        if let Some(row) = rows.get(self.modal_selected) {
                            self.active_model = Some(row.label.clone());
                            self.input.model_label = row.label.clone();
                        }
                    }
                    Some(TuiModal::Sessions) => {
                        let rows =
                            modal_rows(&TuiModal::Sessions, &self.modal_filter, &self.available_sessions);
                        if let Some(row) = rows.get(self.modal_selected) {
                            if row.label == NEW_SESSION_LABEL {
                                // "+ New session": start a brand-new session. The
                                // active session id is cleared until the user sends
                                // their first message, at which point the server
                                // lazily creates the session.
                                self.active_session_id = None;
                                self.session_title = "New session".to_string();
                                self.transcript.clear();
                            } else {
                                // Existing session: the sentinel occupies row 0,
                                // so offset into the real session list by one.
                                if let Some(summary) =
                                    sessions_rows(&self.available_sessions, &self.modal_filter)
                                        .get(self.modal_selected.saturating_sub(1))
                                        .cloned()
                                {
                                    self.active_session_id = Some(summary.id);
                                    self.session_title = summary.title.clone();
                                }
                            }
                        }
                    }
                    Some(TuiModal::Help) => {}
                    Some(TuiModal::Question(_)) => {
                        // Submit the rename prompt: apply the write-in buffer
                        // as the new session title.
                        let answer = self
                            .active_modal
                            .as_mut()
                            .and_then(|modal| match modal {
                                TuiModal::Question(q) => Some(q.buffer.trim().to_string()),
                                _ => None,
                            });
                        self.active_modal = None;
                        self.modal_filter.clear();
                        self.modal_selected = 0;
                        if let Some(answer) = answer.filter(|a| !a.is_empty()) {
                            self.rename_session(answer);
                        }
                    }
                    _ => {}
                }
                self.active_modal = None;
                self.modal_selected = 0;
                self.modal_filter.clear();
            }
            KeyCode::Backspace => {
                if let Some(TuiModal::Question(question)) = self.active_modal.as_mut() {
                    let _ = question.backspace();
                } else if let Some(c) = self.modal_filter.chars().next_back() {
                    let len = c.len_utf8();
                    self.modal_filter.truncate(self.modal_filter.len() - len);
                    self.modal_selected = 0;
                }
            }
            KeyCode::Char(c) => {
                if let Some(TuiModal::Question(question)) = self.active_modal.as_mut() {
                    question.insert_char(c);
                } else {
                    self.modal_filter.push(c);
                    self.modal_selected = 0;
                }
            }
            _ => {}
        }
    }

    /// Recomputes the floating suggestions from the current input buffer.
    ///
    /// The popup is active whenever the buffer starts with `/`. Matches are
    /// recomputed on every keystroke; the selection resets to the top match
    /// whenever the filtered list changes and is clamped otherwise.
    fn refresh_suggestions(&mut self) {
        let was_active = self.command_suggestions.active;
        self.command_suggestions.active = self.input.buffer.starts_with('/');
        if !self.command_suggestions.active {
            self.command_suggestions.matches.clear();
            self.command_suggestions.selected = 0;
            return;
        }
        let query = &self.input.buffer[1..];
        let matches = filter_commands(COMMAND_CATALOG, query);
        let changed = matches != self.command_suggestions.matches;
        self.command_suggestions.matches = matches;
        if changed || !was_active {
            self.command_suggestions.selected = 0;
        } else {
            let last = self.command_suggestions.matches.len().saturating_sub(1);
            self.command_suggestions.selected = self.command_suggestions.selected.min(last);
        }
    }

    /// Executes a command chosen from the suggestions popup: opens the
    /// corresponding modal or performs the local action, then clears the
    /// input buffer and dismisses the popup.
    fn execute_suggestion(&mut self, command: &str) {
        match command {
            "/model" | "/models" => {
                self.active_modal = Some(TuiModal::ModelPicker);
                self.modal_selected = 0;
                self.modal_filter.clear();
            }
            "/sessions" => {
                self.active_modal = Some(TuiModal::Sessions);
                self.modal_selected = 0;
                self.modal_filter.clear();
            }
            "/overseer" => {
                self.active_modal = Some(TuiModal::Overseer);
                self.modal_selected = 0;
                self.modal_filter.clear();
            }
            "/help" => {
                self.active_modal = Some(TuiModal::Help);
            }
            "/clear" => {
                self.transcript.clear();
            }
            "/compact" => {
                self.transcript.push(TranscriptItem::System(
                    "Context compaction triggered.".to_string(),
                ));
            }
            _ => {}
        }
        self.input.clear();
        self.command_suggestions = CommandSuggestionState::default();
    }

    /// Renames the active session (or just the displayed title when no session
    /// is active) and keeps the sessions-modal list in sync.
    fn rename_session(&mut self, title: String) {
        self.session_title = title.clone();
        if let Some(session_id) = self.active_session_id {
            if let Some(session) = self.available_sessions.iter_mut().find(|s| s.id == session_id) {
                session.title = title;
            }
        }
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

    /// Incorporates one server message into app state.
    pub fn handle_server_message(&mut self, msg: WsServerMessage) {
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
                        ..
                    } => {
                        let pending = self.ensure_pending(message_id);
                        pending.tools.push(PendingTool {
                            call_id,
                            card: ToolCardState {
                                tool_name,
                                ..Default::default()
                            },
                        });
                        self.refresh_pending();
                    }
                    SystemEvent::ToolCompleted { call_id, is_error, .. } => {
                        if let Some(pending) = &mut self.pending_assistant {
                            if let Some(tool) = pending
                                .tools
                                .iter_mut()
                                .find(|tool| tool.call_id == call_id)
                            {
                                tool.card.is_error = is_error;
                            }
                            self.refresh_pending();
                        }
                    }
                    SystemEvent::SessionStatusChanged { status, .. } => {
                        if status == SessionStatus::Idle {
                            self.is_running = false;
                        }
                    }
                    SystemEvent::TurnCompleted { .. } => {
                        self.is_running = false;
                        let Some(pending) = self.pending_assistant.take() else {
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
                        self.subagents.push(SubagentInfo {
                            session_id: child_session_id,
                            agent,
                            status: "running".to_string(),
                        });
                    }
                    SystemEvent::SubagentCompleted {
                        child_session_id,
                        success,
                        ..
                    } => {
                        if let Some(agent) = self
                            .subagents
                            .iter_mut()
                            .find(|agent| agent.session_id == child_session_id)
                        {
                            agent.status = if success {
                                "completed".to_string()
                            } else {
                                "failed".to_string()
                            };
                        }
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
                    SystemEvent::SessionRenamed { session_id, title } => {
                        // A background titling task (or `/rename`) renamed the
                        // session: refresh the header title and the sessions
                        // modal list so the switcher stays current.
                        self.session_title = title.clone();
                        if let Some(session) = self
                            .available_sessions
                            .iter_mut()
                            .find(|s| s.id == session_id)
                        {
                            session.title = title;
                        }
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
