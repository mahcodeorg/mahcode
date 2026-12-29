//! What the live connection brings, applied to the state.

use std::collections::HashSet;

use super::state::{Attention, Chat, Request, State};
use crate::model::outbox::SendState;
use crate::model::sidebar::{api as sidebar_api, worker as sidebar_worker};
use crate::model::socket::Incoming;
use crate::model::types::{Message, Role, ToolCall};
use crate::model::wire::{Command, Event, ServerMessage};

/// What a batch of messages left to be done once.
#[derive(Default)]
struct After {
    /// Chats whose rows changed.
    rebuild: HashSet<String>,
    /// Chats to read again.
    reload: HashSet<String>,
    bots: bool,
    /// The overview's list of sessions changed.
    sessions: bool,
    save: bool,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

impl State {
    pub fn live(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Up => self.connected(),
            Incoming::Down => self.disconnected(),
            Incoming::Messages(messages) => {
                let mut after = After::default();
                for message in messages {
                    self.server(message, &mut after);
                }
                self.finish(after);
            }
        }
    }

    /// The chats on screen that may be read: the bot's, and a managed one in front of it.
    fn watched(&self) -> Vec<String> {
        let own = self.bot().filter(|b| !b.private);
        let managed = self.managed.as_ref().filter(|id| {
            let session = self.overview.store.session(id);
            session.is_some_and(|s| !s.private)
        });
        own.map(|b| b.session_id.clone())
            .into_iter()
            .chain(managed.cloned())
            .collect()
    }

    /// Tells the daemon which chats to stream.
    pub(super) fn watch(&self) {
        if let Some(link) = &self.link {
            link(Command::Watch {
                session_ids: self.watched(),
            });
        }
    }

    fn connected(&mut self) {
        self.online = true;
        let back = std::mem::take(&mut self.lost);
        self.watch();
        if !back {
            return;
        }
        // Events were missed: read again what they would have said.
        self.ask(Request::Bots);
        self.ask(Request::BotOrder);
        for chat in self.chats.values_mut() {
            // The daemon sends what still waits again, for the chat it watches.
            chat.waiting.clear();
            chat.retrying = None;
            chat.stopping = false;
        }
        for session_id in self.watched() {
            self.rebuild(&session_id);
            self.reload(&session_id);
            self.load_processes(&session_id);
        }
        if self.overview.compaction_live.is_some() {
            self.refresh_compaction_live();
        }
        self.sidebar.ask(sidebar_worker::Command::RefreshAll);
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
            chat.phase = None;
            chat.last_event_at_ms = None;
            chat.turn_started_at_ms = None;
            chat.streaming_message_id = None;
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
        let chat = self.chats.entry(out.session_id.clone()).or_default();
        if !chat.transcript.contains(id) {
            chat.transcript.merge_latest(vec![out.message()]);
        }
        after.rebuild.insert(out.session_id);
        after.save = true;
    }

    fn server(&mut self, message: ServerMessage, after: &mut After) {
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
                session_id,
                prompt_session_id,
                call_id,
                tool_name,
                canonical_target,
                detail,
            } => {
                let at = if self.chats.contains_key(&prompt_session_id) {
                    prompt_session_id
                } else {
                    session_id
                };
                if let Some(chat) = self.chats.get_mut(&at) {
                    chat.attention = Some(Attention::Permission {
                        call_id,
                        tool: tool_name,
                        target: detail.unwrap_or(canonical_target),
                    });
                }
            }
            ServerMessage::Event(event) => self.event(event, after),
            ServerMessage::Pong | ServerMessage::Other => {}
        }
    }

    /// The loaded chat an event is about, with output expected to follow its end.
    fn streaming(&mut self, session_id: &str, after: &mut After) -> Option<&mut Chat> {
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
        chat.retrying = None;
        after.rebuild.insert(session_id.to_owned());
        Some(chat)
    }

    fn read_sidebar(&self, want: sidebar_api::Want) {
        self.sidebar.ask(sidebar_worker::Command::Fetch(want));
    }

    fn bot_of(&mut self, session_id: &str) -> Option<&mut crate::model::types::Bot> {
        self.bots.iter_mut().find(|b| b.session_id == session_id)
    }

    fn event(&mut self, event: Event, after: &mut After) {
        match event {
            Event::TokenDelta {
                session_id,
                message_id,
                delta,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.streaming(&session_id, after) {
                    chat.last_event_at_ms = Some(now_ms);
                    chat.activity_retry = None;
                    if chat.streaming_message_id.as_deref() != Some(&message_id) {
                        chat.streaming_message_id = Some(message_id.clone());
                        chat.streaming_thinking_len = 0;
                        chat.streaming_content_len = 0;
                    }
                    chat.streaming_content_len += delta.encode_utf16().count();
                    if !delta.is_empty()
                        && !matches!(
                            chat.phase,
                            Some(crate::model::activity::StreamPhase::Writing { .. })
                        )
                    {
                        chat.phase =
                            Some(crate::model::activity::StreamPhase::Writing { since_ms: now_ms });
                    }
                    chat.transcript
                        .step_mut(&message_id, &now())
                        .content
                        .push_str(&delta);
                }
            }
            Event::ThinkingDelta {
                session_id,
                message_id,
                delta,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.streaming(&session_id, after) {
                    chat.last_event_at_ms = Some(now_ms);
                    chat.activity_retry = None;
                    if chat.streaming_message_id.as_deref() != Some(&message_id) {
                        chat.streaming_message_id = Some(message_id.clone());
                        chat.streaming_thinking_len = 0;
                        chat.streaming_content_len = 0;
                    }
                    chat.streaming_thinking_len += delta.encode_utf16().count();
                    if !matches!(
                        chat.phase,
                        Some(crate::model::activity::StreamPhase::Thinking { .. })
                    ) {
                        chat.phase = Some(crate::model::activity::StreamPhase::Thinking {
                            since_ms: now_ms,
                        });
                    }
                    chat.transcript
                        .step_mut(&message_id, &now())
                        .thinking
                        .get_or_insert_default()
                        .push_str(&delta);
                }
            }
            Event::ToolStarted {
                session_id,
                message_id,
                call_id,
                tool_name,
                arguments,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.streaming(&session_id, after) {
                    let args = arguments.unwrap_or_default();
                    chat.last_event_at_ms = Some(now_ms);
                    chat.activity_retry = None;
                    chat.phase = None;
                    chat.streaming_message_id = None;
                    chat.streaming_thinking_len = 0;
                    chat.streaming_content_len = 0;
                    let is_subagent = crate::model::activity::is_subagent_tool(&tool_name);
                    let subagent_name = crate::model::activity::subagent_name_of(&args);
                    chat.running_tools.retain(|t| t.call_id != call_id);
                    chat.running_tools
                        .push(crate::model::activity::RunningTool {
                            call_id: call_id.clone(),
                            name: tool_name.clone(),
                            args: args.clone(),
                            started_at_ms: Some(now_ms),
                            is_subagent,
                            subagent_name,
                        });
                    let step = chat.transcript.step_mut(&message_id, &now());
                    tool_started(step, call_id, tool_name, args);
                }
            }
            Event::ToolCompleted {
                session_id,
                call_id,
                is_error,
                output,
                ..
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.last_event_at_ms = Some(now_ms);
                    chat.streaming_message_id = None;
                    chat.streaming_thinking_len = 0;
                    chat.streaming_content_len = 0;
                    chat.running_tools.retain(|t| t.call_id != call_id);
                    if !chat
                        .running_tools
                        .iter()
                        .any(|t| chat.activity_details_open_for.contains(&t.call_id))
                    {
                        chat.activity_details_open_for.clear();
                    }
                    if chat.running_tools.is_empty() {
                        chat.phase =
                            Some(crate::model::activity::StreamPhase::Model { since_ms: now_ms });
                    }
                    if chat
                        .attention
                        .as_ref()
                        .is_some_and(|a| a.call_id() == call_id)
                    {
                        chat.attention = None;
                    }
                    if chat
                        .transcript
                        .complete_tool(&call_id, is_error, output.as_deref())
                    {
                        after.rebuild.insert(session_id);
                    }
                }
            }
            Event::ProviderRetry {
                session_id,
                message_id,
                attempt,
                max_retries,
                error,
                retry_in_seconds,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    // The partial answer is thrown away and asked for again.
                    if chat.transcript.contains(&message_id) {
                        let step = chat.transcript.step_mut(&message_id, "");
                        step.content.clear();
                        step.thinking = None;
                        step.tool_calls.clear();
                    }
                    chat.streaming_message_id = None;
                    chat.streaming_thinking_len = 0;
                    chat.streaming_content_len = 0;
                    chat.activity_retry = Some((
                        attempt,
                        max_retries,
                        retry_in_seconds,
                        error.clone(),
                        now_ms,
                    ));
                    chat.retrying = Some(format!(
                        "Retry {attempt} of {max_retries} in {retry_in_seconds} s: {error}"
                    ));
                    after.rebuild.insert(session_id);
                }
            }
            Event::QuestionRequested {
                session_id,
                call_id,
                question,
                options,
            } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.attention = Some(Attention::Question {
                        call_id,
                        question,
                        options: options.into_iter().map(|o| o.label).collect(),
                    });
                }
                after.bots |= self.bot_of(&session_id).is_some();
            }
            Event::SessionStatusChanged { session_id, status } => {
                after.sessions = true;
                let running = status == "running";
                let now_ms = chrono::Utc::now().timestamp_millis();
                let was_running = self
                    .bots
                    .iter()
                    .find(|b| b.session_id == session_id)
                    .is_some_and(|b| b.running())
                    || self.chats.get(&session_id).is_some_and(|c| c.running);
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.stopping = false;
                    chat.retrying = None;
                    chat.activity_retry = None;
                    if running {
                        chat.failure = None;
                        chat.attention = None;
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
                if !running {
                    self.mark_read_if_open(&session_id);
                }
                self.forward_compaction_event(&Event::SessionStatusChanged { session_id, status });
            }
            Event::TurnCompleted { session_id } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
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
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    let step = chat.transcript.step_mut(&message_id, &now());
                    step.role = match role.as_str() {
                        "user" => Role::User,
                        "system" => Role::System,
                        _ => Role::Assistant,
                    };
                    step.content = content;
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
                self.accepted(&message_id, after);
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.waiting.retain(|m| m.id != message_id);
                    if !chat.transcript.contains(&message_id) {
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
                // A managed session is read only: nothing of its queue is offered.
                let own = self.bot_of(&session_id).is_some();
                if let Some(chat) = self.chats.get_mut(&session_id).filter(|_| own) {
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
            Event::SessionSummaryProgress {
                session_id,
                delta,
                thinking,
                words,
            } => {
                let ev = Event::SessionSummaryProgress {
                    session_id: session_id.clone(),
                    delta: delta.clone(),
                    thinking,
                    words,
                };
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress.add_output(&delta, thinking, words);
                    if let Some(w) = words {
                        chat.summary_words = w;
                    } else {
                        chat.summary_words = chat.summary_progress.words;
                    }
                }
                self.forward_compaction_event(&ev);
            }
            Event::UtilityRetry {
                session_id,
                discard_preview,
                attempt,
                max_retries,
                retry_in_seconds,
                error,
            } => {
                let ev = Event::UtilityRetry {
                    session_id: session_id.clone(),
                    discard_preview,
                    attempt,
                    max_retries,
                    retry_in_seconds,
                    error: error.clone(),
                };
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress.queued = false;
                    chat.summary_progress.retry = Some(crate::model::compaction::ModelRetry {
                        attempt,
                        max_retries,
                        retry_in_seconds,
                        error,
                    });
                    if discard_preview {
                        chat.summary_progress.words = 0;
                        chat.summary_progress.writing = false;
                        chat.summary_progress.thinking = false;
                        chat.summary_words = 0;
                    }
                }
                self.forward_compaction_event(&ev);
            }
            Event::UtilityQueued {
                session_id,
                waiting,
            } => {
                let ev = Event::UtilityQueued {
                    session_id: session_id.clone(),
                    waiting,
                };
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_progress.queued = waiting;
                }
                self.forward_compaction_event(&ev);
            }
            Event::CompactionStarted { session_id } => {
                after.sessions = true;
                let already_compacting = self
                    .bots
                    .iter()
                    .find(|b| b.session_id == session_id)
                    .is_some_and(|b| b.compacting);
                self.overview
                    .compaction_was_running
                    .insert(session_id.clone());
                self.overview.compaction_hide_at.remove(&session_id);
                if let Some(chat) = self.chats.get_mut(&session_id)
                    && (!already_compacting || chat.summary_started_at_ms.is_none())
                {
                    chat.summary_words = 0;
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = Some(chrono::Utc::now().timestamp_millis());
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.compacting = true;
                }
            }
            Event::CompactionCompleted {
                session_id,
                summary,
                tokens_after,
                compacted_message_count,
            } => {
                let ev = Event::CompactionCompleted {
                    session_id: session_id.clone(),
                    summary,
                    tokens_after,
                    compacted_message_count,
                };
                self.forward_compaction_event(&ev);
                after.sessions = true;
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let stage =
                        super::overview::compaction::to_kit_stage(chat.summary_progress.stage());
                    let elapsed_ms = chat.summary_started_at_ms.map(|ms| (now_ms - ms).max(0));
                    let detail = if stage == super::kit::CondenseStage::Writing {
                        super::kit::words_text(chat.summary_progress.words)
                            .unwrap_or_else(|| "Recent messages are kept as they are.".to_owned())
                    } else {
                        "Recent messages are kept as they are.".to_owned()
                    };
                    self.overview.compaction_last.insert(
                        session_id.clone(),
                        super::overview::compaction::LastCompaction {
                            stage,
                            since_ms: chat.summary_started_at_ms,
                            elapsed_ms,
                            note: None,
                            detail,
                        },
                    );
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = None;
                    chat.summary_words = 0;
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.compacting = false;
                    after.bots = true;
                }
                if self.chats.contains_key(&session_id) {
                    after.reload.insert(session_id);
                }
            }
            Event::SessionMigrationStarted { session_id } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.summary_words = 0;
                    chat.summary_progress = crate::model::compaction::SummaryProgress::default();
                    chat.summary_started_at_ms = Some(chrono::Utc::now().timestamp_millis());
                }
                if let Some(bot) = self.bot_of(&session_id) {
                    bot.summarizing = true;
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
                if self.chats.contains_key(&session_id) {
                    after.reload.insert(session_id);
                }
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
                    bot.selected_model = selected_model;
                }
            }
            Event::SessionRenamed { session_id }
            | Event::SessionDeleted { session_id }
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
            Event::SessionMetadataChanged { .. } => after.sessions = true,
            Event::WorkspaceCreated { workspace } | Event::WorkspaceUpdated { workspace } => {
                self.read_sidebar(sidebar_api::Want::Workspaces(workspace.project_id));
            }
            Event::WorkspaceDeleted { project_id } => {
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
            Event::SubagentSpawned {
                parent_session_id,
                child_session_id,
                agent,
                ..
            } => {
                if let Some(chat) = self.chats.get_mut(&parent_session_id) {
                    chat.background_subagents
                        .retain(|s| s.child_session_id != child_session_id);
                    chat.background_subagents
                        .push(crate::model::activity::BackgroundSubagent {
                            child_session_id,
                            agent,
                            started_at_ms: Some(chrono::Utc::now().timestamp_millis()),
                        });
                }
            }
            Event::SubagentCompleted {
                parent_session_id,
                child_session_id,
                ..
            } => {
                if let Some(chat) = self.chats.get_mut(&parent_session_id) {
                    chat.background_subagents
                        .retain(|s| s.child_session_id != child_session_id);
                }
            }
            Event::ProcessStarted {
                session_id,
                process,
            } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    if chat.loading_processes {
                        chat.processes_stale = true;
                    }
                    chat.background_processes.retain(|p| p.id != process.id);
                    if process.status == "running" {
                        let started_at_ms =
                            chrono::DateTime::parse_from_rfc3339(&process.started_at)
                                .ok()
                                .map(|dt| dt.timestamp_millis());
                        chat.background_processes.insert(
                            0,
                            crate::model::activity::BackgroundProcess {
                                id: process.id,
                                command: process.command,
                                started_at_ms,
                            },
                        );
                    }
                }
            }
            Event::ProcessFinished {
                session_id,
                process,
            } => {
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    if chat.loading_processes {
                        chat.processes_stale = true;
                    }
                    chat.background_processes.retain(|p| p.id != process.id);
                }
            }
            Event::Other => {}
        }
    }
}

fn tool_started(
    step: &mut Message,
    call_id: String,
    tool_name: String,
    arguments: serde_json::Value,
) {
    // A second report of the same call carries fuller arguments.
    if let Some(call) = step.tool_calls.iter_mut().find(|c| c.id == call_id) {
        if !arguments.is_null() {
            call.arguments = arguments;
        }
        return;
    }
    step.tool_calls.push(ToolCall {
        id: call_id,
        tool_name,
        arguments,
        ..ToolCall::default()
    });
}
