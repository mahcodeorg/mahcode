//! What the live connection brings, applied to the state.

mod compaction;
mod stream;

use std::collections::HashSet;

use super::state::{Chat, PendingPermission, PendingQuestion, QuestionDraft, Request, State};
use crate::model::auth::{self, AuthState};
use crate::model::outbox::SendState;
use crate::model::sidebar::{api as sidebar_api, worker as sidebar_worker};
use crate::model::socket::Incoming;
use crate::model::types::{Message, Role};
use crate::model::wire::{Command, Event, ServerMessage};

/// What a batch of messages left to be done once.
#[derive(Default)]
pub(super) struct After {
    /// Chats whose rows changed.
    rebuild: HashSet<String>,
    /// Chats to read again.
    reload: HashSet<String>,
    bots: bool,
    /// The overview's list of sessions changed.
    sessions: bool,
    /// The open overview's bot whose schedules changed.
    schedules: Option<String>,
    /// The Automations page, when open, is read again.
    automations: bool,
    /// The open overview's bot whose mailbox changed.
    mailbox: Option<String>,
    save: bool,
    /// True when the batch changed anything that may be visible on screen.
    changed: bool,
}

pub(super) fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

impl State {
    pub fn live(&mut self, incoming: Incoming) {
        let _ = self.live_changed(incoming);
    }

    /// Applies `incoming` and returns `true` when the window should redraw.
    /// Quiet `process_output` updates for a hidden section or closed viewer return `false`.
    pub fn live_changed(&mut self, incoming: Incoming) -> bool {
        match incoming {
            Incoming::Up => {
                self.connected();
                true
            }
            Incoming::Down => {
                self.disconnected();
                true
            }
            Incoming::Refused { status } => {
                match status {
                    401 => self.auth = AuthState::TokenRejected,
                    429 if !matches!(self.auth, AuthState::Throttled { .. }) => {
                        self.auth = AuthState::Throttled {
                            until_ms: auth::parse_retry_after(None, auth::now_ms()),
                        };
                    }
                    _ => {}
                }
                self.disconnected();
                true
            }
            Incoming::Messages(messages) => {
                let mut after = After::default();
                for message in messages {
                    self.server(message, &mut after);
                }
                let changed = after.changed;
                self.finish(after);
                changed
            }
        }
    }

    /// The bot whose overview is open, when one is.
    fn watching_bot(&self) -> Option<String> {
        self.overview.watching_bot()
    }

    /// A personal bot has no agent mailbox row.
    fn is_personal(&self, bot_id: &str) -> bool {
        self.bots
            .iter()
            .find(|b| b.id == bot_id)
            .is_some_and(|b| b.personal())
    }

    /// The chats on screen that may be read: the bot's, and a managed one in front of it.
    pub(in crate::ui) fn watched(&self) -> Vec<String> {
        let own = self.bot().filter(|b| !b.private);
        let managed = self.managed_session_id().filter(|id| {
            let session = self.overview.store.session(id);
            session.is_some_and(|s| !s.private)
        });
        own.map(|b| b.session_id.clone())
            .into_iter()
            .chain(managed.map(str::to_owned))
            .collect()
    }

    /// Tells the daemon which chats to stream.
    pub(super) fn watch(&mut self) {
        // A chat left now misses the end of its step.
        let watched = self.watched();
        for (session_id, chat) in &mut self.chats {
            if !watched.contains(session_id) {
                chat.steps.lose();
            }
        }
        if let Some(link) = &self.link {
            link(Command::Watch {
                session_ids: self.watched(),
            });
        }
    }

    fn connected(&mut self) {
        self.online = true;
        self.auth = AuthState::Ok;
        let back = std::mem::take(&mut self.lost);
        self.watch();
        for chat in self.chats.values_mut() {
            if let Some(q) = &mut chat.question {
                q.offline_error = false;
            }
            for p in &mut chat.permissions {
                p.offline_error = false;
            }
        }
        if !back {
            return;
        }
        self.session_card.asked_automations.clear();
        self.telemetry_reconnected();
        // Events were missed: read again what they would have said.
        self.reload_child_overlay();
        self.ask(Request::Bots);
        self.ask(Request::BotOrder);
        for chat in self.chats.values_mut() {
            // The daemon sends what still waits again, for the chat it watches.
            chat.waiting.clear();
            chat.question = None;
            chat.permissions.clear();
            chat.retrying = None;
            chat.stopping = false;
        }
        for session_id in self.watched() {
            self.rebuild(&session_id);
            self.reload(&session_id);
            self.load_processes(&session_id);
            self.fetch_session_permission(&session_id);
        }
        if self.overview.compaction_live.is_some() {
            self.refresh_compaction_live();
        }
        // The open overview may have missed changes: read it all again once.
        match self.overview.watching().cloned() {
            Some(crate::ui::overview::Watching::Bot(bot_id)) => self.overview_shown(&bot_id),
            Some(crate::ui::overview::Watching::Session(session_id)) => {
                self.session_overview_reconnected(&session_id);
            }
            None => {}
        }
        self.automations_changed();
        self.memories_changed();
        self.sidebar.ask(sidebar_worker::Command::RefreshAll);
        self.load_status_bar_data();
        self.reset_process_counts();
        self.refresh_open_app_settings();
    }

    fn disconnected(&mut self) {
        self.online = false;
        self.lost = true;
        self.outbox.disconnected();
        for bot in &mut self.bots {
            bot.compacting = false;
        }
        for (session_id, chat) in &mut self.chats {
            chat.summary_progress = crate::model::compaction::SummaryProgress::default();
            chat.summary_started_at_ms = None;
            chat.summary_words = 0;
            chat.awaiting_status = None;
            chat.phase = None;
            chat.last_event_at_ms = None;
            chat.turn_started_at_ms = None;
            chat.streaming_message_id = None;
            chat.steps.lose();
            chat.streaming_thinking_len = 0;
            chat.streaming_content_len = 0;
            chat.running_tools.clear();
            chat.activity_retry = None;
            chat.activity_details_open_for.clear();
            chat.rebuild(session_id, &self.bots, &self.outbox, &self.overview.store);
        }
        self.save();
    }

    fn finish(&mut self, after: After) {
        if after.bots {
            self.ask(Request::Bots);
        }
        if after.sessions {
            self.overview_sessions_changed();
        }
        if let Some(bot_id) = after.schedules {
            self.request(crate::model::overview::api::Want::Schedules(bot_id));
        }
        if after.automations {
            self.automations_changed();
        }
        if let Some(bot_id) = after.mailbox {
            self.request(crate::model::overview::api::Want::Mailbox(bot_id));
        }
        for session_id in &after.rebuild {
            if let Some(chat) = self.chats.get_mut(session_id) {
                chat.unseen |= !chat.at_bottom;
            }
            self.rebuild(session_id);
        }
        self.settle_running();
        for session_id in &after.reload {
            self.reload(session_id);
        }
        self.send_queued();
        if after.save {
            self.save();
        }
    }

    /// The daemon stored the message: it is part of the chat now.
    fn accepted(&mut self, id: &str, after: &mut After) {
        let Some(out) = self.outbox.take(id) else {
            return;
        };
        // The message starts a turn whose status has not arrived: "Working" waits for it.
        let starts =
            !out.steer && out.state == SendState::Sending && !self.running(&out.session_id);
        let chat = self.chats.entry(out.session_id.clone()).or_default();
        if !chat.transcript.contains(id) {
            chat.transcript.merge_latest(vec![out.message()]);
        }
        if starts {
            chat.awaiting_status = Some(None);
        }
        after.rebuild.insert(out.session_id);
        after.save = true;
    }

    fn server(&mut self, message: ServerMessage, after: &mut After) {
        if !matches!(
            &message,
            ServerMessage::Pong
                | ServerMessage::Other
                | ServerMessage::Event(Event::ProcessOutput { .. })
                // Nothing shows until the usage read it starts comes back.
                | ServerMessage::Event(Event::UsageUpdated { .. })
        ) {
            after.changed = true;
        }
        match message {
            ServerMessage::MessageAccepted { message_id } => self.accepted(&message_id, after),
            ServerMessage::SteerAccepted { steer_id } => {
                if let Some(m) = self.outbox.get_mut(&steer_id) {
                    m.state = SendState::Steering;
                    after.rebuild.insert(m.session_id.clone());
                }
            }
            ServerMessage::SteerRejected { steer_id, .. } => {
                if let Some(m) = self.outbox.get_mut(&steer_id) {
                    m.state = SendState::Queued;
                    after.rebuild.insert(m.session_id.clone());
                    after.save = true;
                }
            }
            ServerMessage::Watching { session_ids } => {
                // Anything that happened before this point has to be read.
                after.reload.extend(session_ids);
            }
            ServerMessage::Error { message } => {
                // It answers a command, and commands only name the bot's own session.
                let Some(open) = self.own_session_id() else {
                    return;
                };
                for m in &mut self.outbox.items {
                    if m.session_id == open && m.state == SendState::Sending {
                        m.state = SendState::Failed(message.clone());
                        after.save = true;
                    }
                }
                if let Some(chat) = self.chats.get_mut(&open) {
                    chat.failure = Some(message);
                    after.rebuild.insert(open);
                }
            }
            ServerMessage::PermissionRequested {
                request_id,
                session_id,
                prompt_session_id,
                message_id,
                call_id,
                tool_name,
                canonical_target,
                suggested_directory,
                capability,
                detail,
            } => {
                let prompt = PendingPermission {
                    request_id: request_id.clone(),
                    session_id: session_id.clone(),
                    prompt_session_id: prompt_session_id.clone(),
                    message_id,
                    call_id,
                    tool_name,
                    canonical_target,
                    suggested_directory,
                    capability,
                    detail,
                    offline_error: false,
                };
                for target_id in [&prompt_session_id, &session_id] {
                    if let Some(chat) = self.chats.get_mut(target_id.as_str()) {
                        chat.awaiting_status = None;
                        if !chat.permissions.iter().any(|p| p.request_id == request_id) {
                            chat.permissions.push(prompt.clone());
                            chat.prompt_changed(false);
                        }
                    }
                }
            }
            ServerMessage::Event(event) => {
                self.handle_child_socket_event(&event);
                self.event(event, after);
            }
            ServerMessage::Pong | ServerMessage::Other => {}
        }
    }

    /// The loaded chat an event is about, with output expected to follow its end.
    pub(super) fn streaming(&mut self, session_id: &str, after: &mut After) -> Option<&mut Chat> {
        // A message still unconfirmed is evidently stored once its turn produces output.
        let pending: Vec<String> = self
            .outbox
            .of(session_id)
            .filter(|m| !m.steer && m.state == SendState::Sending)
            .map(|m| m.id.clone())
            .collect();
        for id in pending {
            self.accepted(&id, after);
        }
        let chat = self.chats.get_mut(session_id)?;
        chat.awaiting_status = None;
        chat.retrying = None;
        after.rebuild.insert(session_id.to_owned());
        Some(chat)
    }

    pub(in crate::ui) fn read_sidebar(&self, want: sidebar_api::Want) {
        self.sidebar.ask(sidebar_worker::Command::Fetch(want));
    }

    fn bot_of(&mut self, session_id: &str) -> Option<&mut crate::model::types::Bot> {
        self.bots.iter_mut().find(|b| b.session_id == session_id)
    }

    fn event(&mut self, event: Event, after: &mut After) {
        match event {
            ev @ (Event::TokenDelta { .. }
            | Event::ThinkingDelta { .. }
            | Event::ToolStarted { .. }
            | Event::ToolCompleted { .. }
            | Event::ProviderRetry { .. }
            | Event::SubagentSpawned { .. }
            | Event::SubagentCompleted { .. }
            | Event::ProcessStarted { .. }
            | Event::ProcessFinished { .. }
            | Event::ProcessOutput { .. }) => self.stream_event(ev, after),
            Event::QuestionRequested {
                session_id,
                message_id,
                call_id,
                question,
                options,
                multi,
            } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.awaiting_status = None;
                    let replaced = chat
                        .question
                        .as_ref()
                        .is_none_or(|prev| prev.call_id != call_id);
                    let keep_draft = chat
                        .question_draft
                        .as_ref()
                        .is_some_and(|d| d.call_id == call_id);
                    if !keep_draft {
                        let selected = crate::model::answer::initial_selected(&options, multi);
                        chat.question_draft = Some(QuestionDraft {
                            call_id: call_id.clone(),
                            selected,
                            free_text: rune::TextEdit::default(),
                        });
                    }
                    chat.question = Some(PendingQuestion {
                        message_id,
                        call_id,
                        question,
                        options,
                        multi,
                        offline_error: false,
                    });
                    if replaced {
                        chat.prompt_changed(false);
                    }
                }
                after.bots |= self.bot_of(&session_id).is_some();
            }
            Event::SessionStatusChanged { session_id, status } => {
                after.sessions = true;
                let running = status == "running";
                self.recount_unwatched_processes(&session_id, running);
                let now_ms = chrono::Utc::now().timestamp_millis();
                let was_running = self
                    .bots
                    .iter()
                    .find(|b| b.session_id == session_id)
                    .is_some_and(|b| b.running())
                    || self.chats.get(&session_id).is_some_and(|c| c.running);
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.awaiting_status = None;
                    chat.stopping = false;
                    chat.retrying = None;
                    chat.activity_retry = None;
                    if running {
                        chat.failure = None;
                        chat.clear_question();
                        if !was_running {
                            chat.turn_started_at_ms = Some(now_ms);
                            chat.last_event_at_ms = Some(now_ms);
                            chat.phase = Some(crate::model::activity::StreamPhase::Model {
                                since_ms: now_ms,
                            });
                            chat.streaming_message_id = None;
                            chat.streaming_thinking_len = 0;
                            chat.streaming_content_len = 0;
                        } else {
                            if chat.turn_started_at_ms.is_none() {
                                chat.turn_started_at_ms = Some(now_ms);
                            }
                            if chat.last_event_at_ms.is_none() {
                                chat.last_event_at_ms = Some(now_ms);
                            }
                            if chat.phase.is_none() {
                                chat.phase = Some(crate::model::activity::StreamPhase::Model {
                                    since_ms: now_ms,
                                });
                            }
                        }
                    } else {
                        chat.steps.finish(now_ms);
                        chat.phase = None;
                        chat.last_event_at_ms = None;
                        chat.turn_started_at_ms = None;
                        chat.streaming_message_id = None;
                        chat.streaming_thinking_len = 0;
                        chat.streaming_content_len = 0;
                        chat.running_tools.clear();
                        chat.activity_details_open_for.clear();
                        // Only messages held for a compaction or quota outlive a run.
                        chat.waiting.retain(|m| m.held());
                        after.rebuild.insert(session_id.clone());
                        after.reload.insert(session_id.clone());
                    }
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.status = status.clone();
                    bot.compacting &= running;
                    bot.summarizing &= running;
                    after.bots = true;
                }
                if let Some(session) = self.overview.store.session_mut(&session_id) {
                    session.status = status.clone();
                    session.compacting &= running;
                    session.summarizing &= running;
                }
                for (parent_id, chat) in &mut self.chats {
                    if parent_id == &session_id {
                        continue;
                    }
                    let known = chat.subagents.contains_key(&session_id)
                        || chat.transcript.messages.iter().any(|m| {
                            m.tool_calls.iter().any(|c| {
                                c.child_session_id.as_deref() == Some(session_id.as_str())
                                    || crate::model::subagent::background_child_id(
                                        &c.tool_name,
                                        c.result.as_deref(),
                                    )
                                    .as_deref()
                                        == Some(session_id.as_str())
                            })
                        });
                    if !known {
                        continue;
                    }
                    use crate::model::subagent::{ChildLink, ChildStatus};
                    if running {
                        let entry =
                            chat.subagents
                                .entry(session_id.clone())
                                .or_insert_with(|| ChildLink {
                                    session_id: session_id.clone(),
                                    agent: None,
                                    model: None,
                                    status: ChildStatus::Running,
                                    summary: None,
                                    started_at_ms: Some(now_ms),
                                    ended_at_ms: None,
                                });
                        entry.status = ChildStatus::Running;
                        if entry.started_at_ms.is_none() {
                            entry.started_at_ms = Some(now_ms);
                        }
                        entry.ended_at_ms = None;
                        after.rebuild.insert(parent_id.clone());
                    } else {
                        let prior_status = chat.subagents.get(&session_id).map(|l| l.status);
                        if matches!(
                            prior_status,
                            None | Some(ChildStatus::Running | ChildStatus::Unknown)
                        ) {
                            let child_status = if status == "faulted" {
                                ChildStatus::Failed
                            } else {
                                ChildStatus::Completed
                            };
                            let entry =
                                chat.subagents.entry(session_id.clone()).or_insert_with(|| {
                                    ChildLink {
                                        session_id: session_id.clone(),
                                        agent: None,
                                        model: None,
                                        status: child_status,
                                        summary: None,
                                        started_at_ms: None,
                                        ended_at_ms: Some(now_ms),
                                    }
                                });
                            entry.status = child_status;
                            if entry.ended_at_ms.is_none() {
                                entry.ended_at_ms = Some(now_ms);
                            }
                            after.rebuild.insert(parent_id.clone());
                        }
                    }
                }
                if !running {
                    self.mark_read_if_open(&session_id);
                }
                self.forward_compaction_event(&Event::SessionStatusChanged { session_id, status });
            }
            Event::TurnCompleted { session_id } => {
                for chat in self.chats.values_mut() {
                    let before = chat.permissions.len();
                    chat.permissions.retain(|p| p.session_id != session_id);
                    if chat.permissions.len() != before {
                        chat.prompt_changed(true);
                    }
                }
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.clear_question();
                    chat.steps.finish(chrono::Utc::now().timestamp_millis());
                    after.rebuild.insert(session_id.clone());
                    chat.streaming_message_id = None;
                    chat.streaming_thinking_len = 0;
                    chat.streaming_content_len = 0;
                    after.reload.insert(session_id.clone());
                }
                self.mark_read_if_open(&session_id);
            }
            Event::ErrorOccurred {
                session_id: Some(session_id),
                message,
            } => {
                let err_msg = message.clone();
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.awaiting_status = None;
                    chat.steps.finish(chrono::Utc::now().timestamp_millis());
                    chat.failure = Some(message);
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = None;
                    chat.summary_words = 0;
                    after.rebuild.insert(session_id.clone());
                    after.reload.insert(session_id.clone());
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.compacting = false;
                    after.bots = true;
                }
                self.overview.compaction_was_running.remove(&session_id);
                self.overview.compaction_last.remove(&session_id);
                self.overview.compaction_hide_at.remove(&session_id);
                self.forward_compaction_event(&Event::ErrorOccurred {
                    session_id: Some(session_id),
                    message: err_msg,
                });
            }
            Event::ErrorOccurred { .. } => {}
            Event::MessageAdded {
                session_id,
                message_id,
                role,
                content,
            } => {
                let is_open = self.chat_id().as_deref() == Some(session_id.as_str());
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    if role != "user" {
                        chat.awaiting_status = None;
                    }
                    let is_new = !chat.transcript.contains(&message_id);
                    // As in the web app: a stored copy of the open step ends it untimed; another
                    // message ends it now.
                    if chat.steps.open() == Some(message_id.as_str()) {
                        chat.steps.lose();
                    } else if is_new && role == "assistant" {
                        chat.steps.finish(chrono::Utc::now().timestamp_millis());
                    }
                    let step = chat.transcript.step_mut(&message_id, &now());
                    step.role = match role.as_str() {
                        "user" => Role::User,
                        "system" => Role::System,
                        _ => Role::Assistant,
                    };
                    step.content = content;
                    if is_open && is_new {
                        chat.mark_entering(&message_id);
                    }
                    after.rebuild.insert(session_id.clone());
                }
                self.mark_read_if_open(&session_id);
            }
            Event::UserMessageAdded {
                session_id,
                message_id,
                content,
                origin_session_id,
                origin_title,
                via,
            } => {
                let is_open = self.chat_id().as_deref() == Some(session_id.as_str());
                self.accepted(&message_id, after);
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.waiting.retain(|m| m.id != message_id);
                    if chat.transcript.contains(&message_id) {
                        // Put there from the waiting list, which may know less of its origin.
                        chat.transcript.fill_origin(
                            &message_id,
                            origin_session_id,
                            origin_title,
                            via,
                        );
                    } else {
                        if is_open {
                            chat.mark_entering(&message_id);
                        }
                        chat.transcript.merge_latest(vec![Message {
                            id: message_id,
                            role: Role::User,
                            content,
                            created_at: now(),
                            origin_session_id,
                            origin_title,
                            via,
                            ..Message::default()
                        }]);
                    }
                    after.rebuild.insert(session_id);
                }
            }
            Event::WaitingMessagesChanged {
                session_id,
                messages,
                taken,
            } => {
                for id in &taken {
                    self.accepted(id, after);
                }
                let editable = !self.is_child_session(&session_id);
                if let Some(chat) = self.chats.get_mut(&session_id).filter(|_| editable) {
                    for entry in chat.waiting.iter().filter(|m| taken.contains(&m.id)) {
                        if !chat.transcript.contains(&entry.id) {
                            let mut message =
                                crate::model::outbox::Outgoing::waiting_message(entry);
                            message.created_at = now();
                            chat.transcript.merge_latest(vec![message]);
                        }
                    }
                    chat.waiting = messages;
                    after.rebuild.insert(session_id);
                }
            }
            ev @ (Event::SessionSummaryProgress { .. }
            | Event::UtilityRetry { .. }
            | Event::UtilityQueued { .. }
            | Event::CompactionStarted { .. }
            | Event::CompactionCompleted { .. }) => {
                self.telemetry_event(&ev);
                self.compaction_event(ev, after);
            }
            ev @ (Event::StepProgress { .. }
            | Event::WatchdogStatus { .. }
            | Event::ProjectCompactionSettings { .. }) => self.telemetry_event(&ev),
            Event::SessionMigrationStarted { session_id } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_words = 0;
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = Some(chrono::Utc::now().timestamp_millis());
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.summarizing = true;
                }
                if let Some(session) = self.overview.store.session_mut(&session_id) {
                    session.summarizing = true;
                }
            }
            Event::SessionMigrationFinished { session_id } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = None;
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.summarizing = false;
                    after.bots = true;
                }
                if let Some(session) = self.overview.store.session_mut(&session_id) {
                    session.summarizing = false;
                }
                if self.chats.contains_key(&session_id) {
                    after.reload.insert(session_id.clone());
                }
                self.refresh_open_session_permission(&session_id);
            }
            Event::BotContextUpdateStarted { bot_id, .. } => {
                let clock = self.overview.update_card.hide_at.unwrap_or(0.0);
                self.overview.update_card.bot_id = bot_id.clone();
                self.overview.update_card.was_updating = true;
                self.overview.update_card.phase =
                    super::overview::context_state::UpdatePhase::Running;
                self.overview.update_card.furthest = 0.0;
                self.overview.update_card.progress = None;
                self.overview.update_card.error = None;
                self.overview.update_card.hide_at = None;
                if let Some(ses) = self.overview.context_session.as_mut()
                    && ses.bot_id == bot_id
                    && let Some(d) = ses.data.as_mut()
                {
                    d.updating = true;
                }
                let _ = clock;
                self.request(crate::model::overview::api::Want::Context(bot_id));
            }
            Event::BotContextProgress {
                bot_id,
                stage,
                chunk,
                chunks,
                retry,
                queued,
                ..
            } => {
                let prog = crate::model::context::BotContextProgress {
                    stage,
                    chunk,
                    chunks,
                    retry,
                    queued,
                };
                if self.overview.update_card.bot_id == bot_id {
                    let frac = crate::model::context::progress_fraction(Some(&prog));
                    if frac > self.overview.update_card.furthest {
                        self.overview.update_card.furthest = frac;
                    }
                    self.overview.update_card.progress = Some(prog.clone());
                    self.overview.update_card.phase =
                        super::overview::context_state::UpdatePhase::Running;
                    self.overview.update_card.was_updating = true;
                }
                if let Some(ses) = self.overview.context_session.as_mut()
                    && ses.bot_id == bot_id
                    && let Some(d) = ses.data.as_mut()
                {
                    d.updating = true;
                    d.progress = Some(prog);
                }
            }
            Event::BotContextUpdateFinished {
                bot_id, ok, error, ..
            } => {
                if self.overview.update_card.bot_id == bot_id {
                    self.overview.update_card.was_updating = false;
                    if ok {
                        self.overview.update_card.phase =
                            super::overview::context_state::UpdatePhase::Done;
                        self.overview.update_card.error = None;
                        self.overview.update_card.hide_at = None;
                    } else {
                        self.overview.update_card.phase =
                            super::overview::context_state::UpdatePhase::Failed;
                        self.overview.update_card.error = error.clone();
                    }
                }
                if let Some(ses) = self.overview.context_session.as_mut()
                    && ses.bot_id == bot_id
                    && let Some(d) = ses.data.as_mut()
                {
                    d.updating = false;
                    if !ok {
                        d.last_error = error;
                    }
                }
                self.request(crate::model::overview::api::Want::Context(bot_id));
            }
            Event::BotContextChanged { bot_id, .. } => {
                self.request(crate::model::overview::api::Want::Context(bot_id.clone()));
                if self
                    .overview
                    .context_session
                    .as_ref()
                    .is_some_and(|ses| ses.bot_id == bot_id)
                {
                    self.refresh_bot_context();
                }
            }
            Event::SessionHistoryChanged { session_id } => {
                if self.chats.contains_key(&session_id) {
                    after.reload.insert(session_id);
                }
            }
            Event::SessionReadChanged { session_id, unread } => {
                after.sessions = true;
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.unread = unread;
                }
            }
            Event::SessionModelChanged {
                session_id,
                selected_model,
            } => {
                after.sessions = true;
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.selected_model = selected_model.clone();
                }
                if let Some(session) = self.overview.store.session_mut(&session_id) {
                    session.selected_model = selected_model;
                }
                self.refresh_open_session_permission(&session_id);
            }
            Event::SessionDeleted { session_id } => {
                self.on_session_deleted(&session_id, true);
                self.forget_session_overlay_for(&session_id);
                after.sessions = true;
                after.bots |= self.bot_of(&session_id).is_some();
            }
            Event::SessionRenamed { session_id }
            | Event::SessionAttentionChanged { session_id } => {
                after.sessions = true;
                after.bots |= self.bot_of(&session_id).is_some();
            }
            // A new bot comes with a new session.
            Event::SessionCreated { .. } => {
                after.bots = true;
                after.sessions = true;
                // It may be the first of a new project; there is no event for those.
                self.read_sidebar(sidebar_api::Want::Projects);
            }
            Event::SessionMetadataChanged { session_id, .. } => {
                after.sessions = true;
                self.refresh_open_session_permission(&session_id);
            }
            Event::WorkspaceCreated { workspace } | Event::WorkspaceUpdated { workspace } => {
                self.read_sidebar(sidebar_api::Want::Workspaces(workspace.project_id));
            }
            Event::WorkspaceDeleted {
                workspace_id,
                project_id,
            } => {
                self.forget_workspace(&workspace_id);
                self.read_sidebar(sidebar_api::Want::Workspaces(project_id));
            }
            Event::BotAccessChanged { session_id } => {
                after.bots = true;
                if let Some(bot) = self.bots.iter().find(|b| b.session_id == session_id) {
                    self.ask(Request::Access {
                        bot_id: bot.id.clone(),
                        session_id,
                    });
                }
            }
            Event::UiStateChanged { revision, state } => {
                if let Some(rev) = revision
                    && rev <= self.ui_state_revision
                {
                    return;
                }
                if let Some(doc) = state {
                    self.apply_ui_state_doc(doc, true);
                } else {
                    self.ask(Request::BotOrder);
                    self.read_sidebar(sidebar_api::Want::UiState);
                }
            }
            Event::AutomationUpdated {} | Event::AutomationRun {} => {
                after.bots = true;
                after.schedules = self.watching_bot();
                after.automations = true;
            }
            Event::ReflectionStarted {} => {
                self.reflection_started();
                after.changed = true;
            }
            Event::ReflectionFinished {} => {
                self.reflection_finished();
                after.changed = true;
            }
            Event::MailboxChanged {} => {
                if let Some(bot_id) = self.watching_bot()
                    && !self.is_personal(&bot_id)
                {
                    after.mailbox = Some(bot_id);
                }
            }
            // Nothing shows until the read comes back, so no frame is asked for here.
            Event::UsageUpdated { .. } => {
                self.load_usage_overview();
                self.telemetry_usage_updated();
            }
            Event::Other => {}
        }
    }
}
