//! Live event application and descendant discovery for child transcripts.

use crate::model::child_event_log::event_session_id;
use crate::model::subagent::{ChildLink, ChildStatus};
use crate::model::types::ToolCall;
use crate::model::wire::Event;
use crate::ui::state::{Chat, State};

impl State {
    pub(in crate::ui) fn handle_child_socket_event(&mut self, event: &Event) -> bool {
        self.child_log.record(event);
        let Some(overlay) = self.child_overlay.as_mut() else {
            return false;
        };
        let target_id = &overlay.session_id;

        if let Event::SubagentCompleted {
            child_session_id,
            success,
            ..
        } = event
            && child_session_id == target_id
        {
            overlay.finished = Some(*success);
            overlay.completed_at = Some(std::time::Instant::now());
        } else if let Event::SessionStatusChanged { session_id, status } = event
            && session_id == target_id
        {
            if status == "running" {
                overlay.finished = None;
            }
            overlay.status_during_read = true;
            let record =
                overlay
                    .record
                    .get_or_insert_with(|| crate::model::overview::types::Session {
                        id: target_id.clone(),
                        ..Default::default()
                    });
            record.status.clone_from(status);
            record.status_changed_at = Some(chrono::Utc::now().to_rfc3339());
        } else if let Event::SessionStatusChanged { session_id, status } = event {
            return crate::ui::live::child_status::update(
                &mut overlay.chat,
                session_id,
                status,
                chrono::Utc::now().timestamp_millis(),
            );
        } else if event_session_id(event) == Some(target_id.as_str()) {
            overlay.live_events += 1;
        } else if !matches!(
            event,
            Event::SubagentSpawned {
                parent_session_id, ..
            } | Event::SubagentCompleted {
                parent_session_id, ..
            } if parent_session_id == target_id
        ) {
            return false;
        }

        if overlay.chat.loaded {
            if let Event::ToolStarted {
                call_id, tool_name, ..
            } = event
                && crate::ui::transcript::diff::is_diff_tool_name(tool_name)
            {
                self.diff_ui
                    .note_args_changed(&format!("child-{target_id}:{call_id}"));
            }
            apply_child_event(&mut overlay.chat, target_id, event);
        }
        let fallback = self.child_stack.last().and_then(|c| c.status);
        overlay.chat.running = overlay.status(fallback) == ChildStatus::Running;
        if !overlay.chat.running {
            overlay.chat.activity_retry = None;
            overlay.chat.retrying = None;
        }
        true
    }

    pub(in crate::ui) fn rebuild_child_overlay(&mut self) {
        if let Some(overlay) = self.child_overlay.as_mut() {
            let links_changed = overlay.chat.subagents_dirty;
            overlay.chat.rebuild_rows(
                &overlay.session_id,
                &self.bots,
                &self.outbox,
                &self.overview.store,
            );
            if links_changed {
                register_transcript_children(
                    &mut self.child_log,
                    &overlay.session_id,
                    &overlay.chat,
                );
            }
        }
    }
}

pub(super) fn apply_child_event(chat: &mut Chat, target_id: &str, event: &Event) {
    let now_ms = chrono::Utc::now().timestamp_millis();
    if event_session_id(event) == Some(target_id) {
        chat.phase =
            crate::model::activity::next_phase(chat.phase.take(), event, chat.running, now_ms);
        chat.last_event_at_ms = Some(now_ms);
    }
    if matches!(
        event,
        Event::ToolStarted { .. }
            | Event::ToolCompleted { .. }
            | Event::SubagentSpawned { .. }
            | Event::SubagentCompleted { .. }
            | Event::ProviderRetry { .. }
    ) {
        chat.subagents_dirty = true;
    }
    match event {
        Event::ThinkingDelta {
            session_id,
            message_id,
            delta,
        } if session_id == target_id => {
            chat.retrying = None;
            chat.activity_retry = None;
            chat.streaming_message_id = Some(message_id.clone());
            chat.turn_started_at_ms.get_or_insert(now_ms);
            chat.streaming_thinking_len += delta.len();
            let step = chat.transcript.step_mut(message_id, "");
            let thinking = step.thinking.get_or_insert_with(String::new);
            thinking.push_str(delta);
        }
        Event::TokenDelta {
            session_id,
            message_id,
            delta,
        } if session_id == target_id => {
            let step = chat.transcript.step_mut(message_id, "");
            step.content.push_str(delta);
            chat.retrying = None;
            chat.activity_retry = None;
            chat.streaming_message_id = Some(message_id.clone());
            chat.turn_started_at_ms.get_or_insert(now_ms);
            chat.streaming_content_len += delta.len();
        }
        Event::ProviderRetry {
            session_id,
            message_id,
            attempt,
            max_retries,
            error,
            retry_in_seconds,
        } if session_id == target_id => {
            if chat.transcript.contains(message_id) {
                let step = chat.transcript.step_mut(message_id, "");
                step.content.clear();
                step.thinking = None;
                step.tool_calls.clear();
            }
            chat.streaming_message_id = None;
            chat.streaming_content_len = 0;
            chat.streaming_thinking_len = 0;
            chat.activity_retry = Some((
                *attempt,
                *max_retries,
                *retry_in_seconds,
                error.clone(),
                now_ms,
            ));
            chat.retrying = Some(format!(
                "Retry {attempt} of {max_retries} in {retry_in_seconds} s: {error}"
            ));
        }
        Event::ProcessStarted {
            session_id,
            process,
        }
        | Event::ProcessFinished {
            session_id,
            process,
        } if session_id == target_id => {
            chat.record_process(
                process.tool_call_id.as_deref(),
                &process.status,
                process.exit_code,
            );
            crate::model::processes::upsert(&mut chat.processes, process.clone());
        }
        Event::ToolStarted {
            session_id,
            message_id,
            call_id,
            tool_name,
            arguments,
        } if session_id == target_id => {
            let step = chat.transcript.step_mut(message_id, "");
            if let Some(existing) = step.tool_calls.iter_mut().find(|c| c.id == *call_id) {
                if let Some(args) = arguments
                    && !args.is_null()
                {
                    existing.arguments = args.clone();
                }
            } else {
                step.tool_calls.push(ToolCall {
                    id: call_id.clone(),
                    tool_name: tool_name.clone(),
                    arguments: arguments.clone().unwrap_or(serde_json::Value::Null),
                    ..ToolCall::default()
                });
            }
        }
        Event::ToolCompleted {
            session_id,
            call_id,
            is_error,
            output,
            ..
        } if session_id == target_id => {
            chat.transcript
                .complete_tool(call_id, *is_error, output.as_deref());
        }
        Event::SubagentSpawned {
            parent_session_id,
            child_session_id,
            call_id,
            agent,
            model_id,
        } if parent_session_id == target_id => {
            let entry = chat
                .subagents
                .entry(child_session_id.clone())
                .or_insert_with(|| ChildLink {
                    session_id: child_session_id.clone(),
                    agent: None,
                    model: None,
                    status: ChildStatus::Running,
                    summary: None,
                    started_at_ms: Some(now_ms),
                    ended_at_ms: None,
                });
            if !agent.trim().is_empty() {
                entry.agent = Some(agent.clone());
            }
            if model_id.is_some() {
                entry.model = model_id.clone();
            }
            entry.status = ChildStatus::Running;
            if let Some(cid) = call_id {
                chat.subagent_calls
                    .insert(cid.clone(), child_session_id.clone());
                if let Some(call) = chat
                    .transcript
                    .messages
                    .iter_mut()
                    .rev()
                    .flat_map(|m| m.tool_calls.iter_mut())
                    .find(|c| c.id == *cid)
                {
                    call.child_session_id = Some(child_session_id.clone());
                }
            }
        }
        Event::SubagentCompleted {
            parent_session_id,
            child_session_id,
            success,
            summary,
        } if parent_session_id == target_id => {
            let entry = chat
                .subagents
                .entry(child_session_id.clone())
                .or_insert_with(|| ChildLink {
                    session_id: child_session_id.clone(),
                    agent: None,
                    model: None,
                    status: ChildStatus::Unknown,
                    summary: None,
                    started_at_ms: None,
                    ended_at_ms: None,
                });
            entry.status = if *success {
                ChildStatus::Completed
            } else {
                ChildStatus::Failed
            };
            if summary.is_some() {
                entry.summary = summary.clone();
            }
            entry.ended_at_ms = Some(now_ms);
        }
        _ => {}
    }
}

pub(in crate::ui) fn register_transcript_children(
    log: &mut crate::model::child_event_log::ChildEventLog,
    parent: &str,
    chat: &Chat,
) {
    if parent != log.root_session_id() && !log.knows(parent) {
        return;
    }
    for id in chat
        .resolved_subagents
        .values()
        .filter_map(|sub| sub.session_id.as_deref())
    {
        log.register(parent, id);
    }
    for call in chat.transcript.messages.iter().flat_map(|m| &m.tool_calls) {
        if crate::model::tool_label::is_create_session_tool(&call.tool_name)
            && let Some(child) =
                crate::model::attached_session::create_session_id(call.result.as_deref())
        {
            log.register(parent, &child);
        }
    }
}

impl State {
    pub(in crate::ui) fn register_listed_children(&mut self) {
        let sessions = self.overview.store.sessions().data.unwrap_or(&[]);
        // List order is independent of ancestry.
        loop {
            let mut changed = false;
            for session in sessions
                .iter()
                .filter(|session| !self.bots.iter().any(|bot| bot.session_id == session.id))
            {
                for parent in [&session.parent_session_id, &session.owner_session_id]
                    .into_iter()
                    .flatten()
                {
                    changed |= self.child_log.register(parent, &session.id);
                }
            }
            if !changed {
                break;
            }
        }
    }
}
