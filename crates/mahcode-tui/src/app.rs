//! Full-screen terminal application loop.
//!
//! [`App`] coordinates TUI state — the transcript, the input bar, the side
//! panel, active modals, and the double-ESC abort state machine — handles
//! key events and server messages, and renders one frame at a time with
//! Ratatui.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget};

use crate::layout::{header_chunks, layout, modal_rect};
use crate::modals::{modal_row_count, modal_rows, ModalWidget, TuiModal};
use crate::widgets::{
    CommandSuggestionState, COMMAND_CATALOG, CommandSuggestionsWidget, filter_commands,
    InputState, InputWidget, ThinkingState, ToolCardState, TranscriptState, TranscriptWidget,
};
use crate::widgets::commands::suggestion_popup_rect;
use crate::{
    MarkdownRenderer, TuiTheme, TuiWsSender, TranscriptItem, WsCommand, WsServerMessage,
};
use mahcode_core::{MessageId, SessionId, SystemEvent, TokenUsage};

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
            active_model: Some("claude-3-7-sonnet".to_string()),
            modal_selected: 0,
            modal_filter: String::new(),
            session_token_usage: TokenUsage::default(),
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
    fn token_metric(&self) -> String {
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

        match key.code {
            KeyCode::Esc => match self.abort_state {
                AbortState::Idle => self.abort_state = AbortState::Armed,
                AbortState::Armed => {
                    self.abort_state = AbortState::Aborted;
                    if let Some(session_id) = self.active_session_id {
                        ws_sender.send(crate::WsCommand::Cancel { session_id });
                    }
                }
                AbortState::Aborted => self.abort_state = AbortState::Idle,
            },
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
                        Some(_) if is_slash => {
                            self.transcript.push(TranscriptItem::System(format!(
                                "Unknown command '{content}'. Type /help for available commands."
                            )));
                        }
                        _ => {
                            self.transcript.push(TranscriptItem::User(content.clone()));
                            if let Some(session_id) = self.active_session_id {
                                ws_sender.send(WsCommand::SendMessage {
                                    session_id,
                                    content,
                                });
                            }
                        }
                    }
                }
            }
            KeyCode::Char(c) => {
                self.input.insert_char(c);
            }
            _ => {}
        }

        self.refresh_suggestions();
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
                );
                self.modal_selected = self.modal_selected.saturating_sub(1).min(len);
            }
            KeyCode::Down => {
                let len = modal_row_count(
                    self.active_modal.as_ref().expect("handle_modal_key is only called with a modal open"),
                    &self.modal_filter,
                );
                self.modal_selected = (self.modal_selected + 1).min(len);
            }
            KeyCode::Enter => {
                match self.active_modal {
                    Some(TuiModal::ModelPicker) => {
                        let rows = modal_rows(&TuiModal::ModelPicker, &self.modal_filter);
                        if let Some(row) = rows.get(self.modal_selected) {
                            self.active_model = Some(row.label.clone());
                            self.input.model_label = row.label.clone();
                        }
                    }
                    Some(TuiModal::Sessions) => {
                        // Session switching is wired to the session store in a
                        // later unit; for now the modal simply closes.
                    }
                    Some(TuiModal::Help) => {}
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
        };
        self.transcript.push(item);
        let index = self.transcript.items().len().saturating_sub(1);
        self.pending_assistant = Some(PendingAssistant {
            message_id,
            content: String::new(),
            thinking: None,
            tools: Vec::new(),
            transcript_index: index,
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
                    SystemEvent::TurnCompleted { .. } => {
                        let Some(pending) = self.pending_assistant.take() else {
                            return;
                        };
                        let thinking = pending.thinking.map(|thinking| thinking.finish());
                        let item = TranscriptItem::Assistant {
                            content: pending.content,
                            thinking,
                            tools: pending.tools.into_iter().map(|tool| tool.card).collect(),
                        };
                        self.transcript.replace_at(pending.transcript_index, item);
                    }
                    SystemEvent::ErrorOccurred { message, .. } => {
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
                    _ => {}
                }
            }
        }
    }

    /// Renders one full frame: layout bands, header chips, transcript,
    /// side drawer, input bar, keybinding status line, and any active modal
    /// overlay.
    ///
    /// # Panics
    ///
    /// Never: the side drawer is only computed for an open side panel, so
    /// the drawer match arm is exhaustive in practice.
    pub fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        let buf = frame.buffer_mut();
        let areas = layout(
            area,
            (self.side_panel != SidePanelMode::None).then_some(self.side_panel),
        );

        // ---- header ----
        let header = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.theme.border));
        header.render(areas.header, buf);

        let [connection, model, overseer] = header_chunks(areas.header);
        let status = if self.connected { "● Connected" } else { "○ Disconnected" };
        let status_color = if self.connected { self.theme.success } else { self.theme.danger };
        Paragraph::new(Line::from(Span::styled(status, Style::default().fg(status_color))))
            .render(connection, buf);
        Paragraph::new(Line::from(Span::styled(
            format!(
                "Model: {}",
                self.active_model.as_deref().unwrap_or("—")
            ),
            Style::default().fg(self.theme.text_muted),
        )))
        .render(model, buf);
        let overseer_label = match self.side_panel {
            SidePanelMode::Overseer(_) => "Overseer: active",
            _ => "Overseer: idle",
        };
        Paragraph::new(Line::from(Span::styled(overseer_label, Style::default().fg(self.theme.text_muted))))
            .render(overseer, buf);

        // ---- central transcript viewport ----
        // `TranscriptWidget` normalizes scrolling while rendering, so render
        // onto a clone and keep `&self` on this method.
        let mut transcript = self.transcript.clone();
        TranscriptWidget {
            state: &mut transcript,
            theme: &self.theme,
            renderer: &self.renderer,
            width: areas.transcript.width,
        }
        .render(areas.transcript, buf);

        // ---- optional right-hand side drawer ----
        if let Some(drawer) = areas.side_drawer {
            let (title, body) = match self.side_panel {
                SidePanelMode::Telemetry => ("Telemetry".to_string(), String::new()),
                SidePanelMode::Subagent(index) => (
                    format!("Subagent {index}"),
                    self.subagents
                        .get(index)
                        .map(|agent| format!("{} — {}", agent.agent, agent.status))
                        .unwrap_or_else(|| "—".to_string()),
                ),
                SidePanelMode::Overseer(_) => (
                    "Overseer".to_string(),
                    self.overseer_runs
                        .last()
                        .map(|run| {
                            format!(
                                "{} — {} ({} ms)",
                                run.recipe, run.action_taken, run.duration_ms
                            )
                        })
                        .unwrap_or_else(|| "—".to_string()),
                ),
                SidePanelMode::None => ("—".to_string(), "—".to_string()),
            };
            let drawer_block = Block::default().borders(Borders::ALL).title(title);
            let drawer_inner = drawer_block.inner(drawer);
            drawer_block.render(drawer, buf);
            match self.side_panel {
                SidePanelMode::Telemetry => {
                    // Rich telemetry readout: context-window gauge, token
                    // breakdown, active model/provider, and subagent count.
                    Paragraph::new(Text::from(crate::telemetry::telemetry_lines(
                        &self.session_token_usage,
                        &self.active_model,
                        self.subagents.len(),
                        &self.theme,
                        drawer_inner.width,
                    )))
                    .render(drawer_inner, buf);
                }
                _ => {
                    Paragraph::new(Line::from(Span::styled(
                        body,
                        Style::default().fg(self.theme.text_muted),
                    )))
                    .render(drawer_inner, buf);
                }
            }
        }

        // ---- bottom input bar, subline, and status line ----
        InputWidget {
            state: &self.input,
            theme: &self.theme,
        }
        .render(areas.input, buf);

        // ---- floating command suggestions above the input bar ----
        if self.command_suggestions.active && !self.command_suggestions.matches.is_empty() {
            if let Some(popup) = suggestion_popup_rect(
                areas.input,
                self.command_suggestions.matches.len(),
                areas.transcript.y,
            ) {
                CommandSuggestionsWidget {
                    state: &self.command_suggestions,
                    theme: &self.theme,
                }
                .render(popup, buf);
            }
        }

        // Left: cwd + git branch (superseded by the abort hint while
        // armed/aborted). Right: token metric and keybinding hints.
        let left = match self.abort_state {
            AbortState::Armed => "Press ESC again to abort".to_string(),
            AbortState::Aborted => "Run aborted".to_string(),
            _ => format!("{}:{}", self.cwd, self.git_branch),
        };
        Paragraph::new(Line::from(Span::styled(
            &left,
            Style::default().fg(self.theme.text_muted),
        )))
        .render(areas.keybind_status, buf);

        let right = format!(
            "{}   ctrl+p commands   ?: help   tab: side panel",
            self.token_metric()
        );
        let right_width = right.len().min(areas.keybind_status.width as usize) as u16;
        let right_x = areas
            .keybind_status
            .x
            .saturating_add(areas.keybind_status.width.saturating_sub(right_width));
        Paragraph::new(Line::from(Span::styled(
            &right,
            Style::default().fg(self.theme.text_muted),
        )))
        .render(
            Rect::new(
                right_x,
                areas.keybind_status.y,
                right_width,
                areas.keybind_status.height,
            ),
            buf,
        );

        // ---- modal overlay ----
        if let Some(modal) = &self.active_modal {
            let popup = modal_rect(area, 80, 65, 40, area.width, 10, area.height);
            Clear.render(popup, buf);
            ModalWidget {
                modal,
                theme: &self.theme,
                filter: &self.modal_filter,
                selected: self.modal_selected,
            }
            .render(popup, buf);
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
#[path = "app_commands_tests.rs"]
mod app_commands_tests;

#[cfg(test)]
#[path = "app_modals_tests.rs"]
mod app_modals_tests;
