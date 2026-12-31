//! Streaming token/thinking, tool call, retry, subagent, and background process event handlers.

use super::super::state::State;
use super::{After, now};
use crate::model::types::{Message, ToolCall};
use crate::model::wire::Event;

impl State {
    pub(super) fn stream_event(&mut self, event: Event, after: &mut After) {
        match event {
            Event::TokenDelta {
                session_id,
                message_id,
                delta,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                let is_open = self.chat_id().as_deref() == Some(session_id.as_str());
                if let Some(chat) = self.streaming(&session_id, after) {
                    chat.last_event_at_ms = Some(now_ms);
                    chat.activity_retry = None;
                    if chat.streaming_message_id.as_deref() != Some(&message_id) {
                        chat.streaming_message_id = Some(message_id.clone());
                        chat.streaming_thinking_len = 0;
                        chat.streaming_content_len = 0;
                    }
                    chat.streaming_content_len += delta.encode_utf16().count();
                    if !delta.is_empty() {
                        chat.steps.heard(&message_id, now_ms, false);
                    }
                    if !delta.is_empty()
                        && !matches!(
                            chat.phase,
                            Some(crate::model::activity::StreamPhase::Writing { .. })
                        )
                    {
                        chat.phase =
                            Some(crate::model::activity::StreamPhase::Writing { since_ms: now_ms });
                    }
                    if is_open
                        && !delta.trim().is_empty()
                        && chat
                            .transcript
                            .messages
                            .iter()
                            .rev()
                            .find(|m| m.id == message_id)
                            .is_none_or(|m| m.content.trim().is_empty())
                    {
                        chat.mark_entering(&message_id);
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
                let is_open = self.chat_id().as_deref() == Some(session_id.as_str());
                if let Some(chat) = self.streaming(&session_id, after) {
                    chat.last_event_at_ms = Some(now_ms);
                    chat.activity_retry = None;
                    if chat.streaming_message_id.as_deref() != Some(&message_id) {
                        chat.streaming_message_id = Some(message_id.clone());
                        chat.streaming_thinking_len = 0;
                        chat.streaming_content_len = 0;
                    }
                    chat.streaming_thinking_len += delta.encode_utf16().count();
                    chat.steps.heard(&message_id, now_ms, true);
                    if !matches!(
                        chat.phase,
                        Some(crate::model::activity::StreamPhase::Thinking { .. })
                    ) {
                        chat.phase = Some(crate::model::activity::StreamPhase::Thinking {
                            since_ms: now_ms,
                        });
                    }
                    if is_open && !chat.transcript.contains(&message_id) {
                        chat.mark_entering(&format!("{message_id}:think"));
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
                    chat.steps.heard(&message_id, now_ms, false);
                    chat.streaming_message_id = None;
                    chat.streaming_thinking_len = 0;
                    chat.streaming_content_len = 0;
                    let is_subagent = crate::model::activity::is_subagent_tool(&tool_name);
                    chat.subagents_dirty |= is_subagent;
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
                    let updated = tool_started(step, call_id, tool_name, args);
                    if let Some(cid) = updated {
                        self.diff_ui.note_args_changed(&cid);
                    }
                }
            }
            Event::ToolCompleted {
                session_id,
                call_id,
                is_error,
                output,
                ..
            } => {
                for chat in self.chats.values_mut() {
                    let before = chat.permissions.len();
                    chat.permissions
                        .retain(|p| !(p.session_id == session_id && p.call_id == call_id));
                    if chat.permissions.len() != before {
                        chat.prompt_changed(true);
                    }
                }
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
                    if chat.question.as_ref().is_some_and(|q| q.call_id == call_id) {
                        chat.clear_question();
                    }
                    if chat
                        .transcript
                        .complete_tool(&call_id, is_error, output.as_deref())
                    {
                        chat.subagents_dirty |= chat.resolved_subagents.contains_key(&call_id);
                        if !is_error
                            && let Some(call) = chat
                                .transcript
                                .messages
                                .iter_mut()
                                .rev()
                                .flat_map(|m| m.tool_calls.iter_mut())
                                .find(|c| c.id == call_id)
                            && let Some(child_id) = crate::model::subagent::background_child_id(
                                &call.tool_name,
                                output.as_deref(),
                            )
                        {
                            if call.child_session_id.is_none() {
                                call.child_session_id = Some(child_id.clone());
                            }
                            chat.subagents.entry(child_id.clone()).or_insert(
                                crate::model::subagent::ChildLink {
                                    session_id: child_id,
                                    agent: None,
                                    model: None,
                                    status: crate::model::subagent::ChildStatus::Running,
                                    summary: None,
                                    started_at_ms: Some(now_ms),
                                    ended_at_ms: None,
                                },
                            );
                        }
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
                    chat.subagents_dirty = true;
                    // The partial answer is thrown away and asked for again.
                    let mut cleared = Vec::new();
                    if chat.transcript.contains(&message_id) {
                        let step = chat.transcript.step_mut(&message_id, "");
                        cleared.extend(step.tool_calls.iter().map(|c| c.id.clone()));
                        step.content.clear();
                        step.thinking = None;
                        step.tool_calls.clear();
                    }
                    for cid in cleared {
                        self.diff_ui.note_args_changed(&cid);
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
            Event::SubagentSpawned {
                parent_session_id,
                child_session_id,
                call_id,
                agent,
                model_id,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.chats.get_mut(&parent_session_id) {
                    chat.subagents_dirty = true;
                    chat.background_subagents
                        .retain(|s| s.child_session_id != child_session_id);
                    chat.background_subagents
                        .push(crate::model::activity::BackgroundSubagent {
                            child_session_id: child_session_id.clone(),
                            agent: agent.clone(),
                            started_at_ms: Some(now_ms),
                        });
                    let entry = chat
                        .subagents
                        .entry(child_session_id.clone())
                        .or_insert_with(|| crate::model::subagent::ChildLink {
                            session_id: child_session_id.clone(),
                            agent: None,
                            model: None,
                            status: crate::model::subagent::ChildStatus::Running,
                            summary: None,
                            started_at_ms: Some(now_ms),
                            ended_at_ms: None,
                        });
                    if !agent.trim().is_empty() {
                        entry.agent = Some(agent);
                    }
                    if model_id.is_some() {
                        entry.model = model_id;
                    }
                    entry.status = crate::model::subagent::ChildStatus::Running;
                    if entry.started_at_ms.is_none() {
                        entry.started_at_ms = Some(now_ms);
                    }
                    entry.ended_at_ms = None;
                    if let Some(cid) = call_id {
                        chat.subagent_calls
                            .insert(cid.clone(), child_session_id.clone());
                        if let Some(call) = chat
                            .transcript
                            .messages
                            .iter_mut()
                            .rev()
                            .flat_map(|m| m.tool_calls.iter_mut())
                            .find(|c| c.id == cid)
                        {
                            call.child_session_id = Some(child_session_id);
                        }
                    }
                    after.rebuild.insert(parent_session_id);
                }
            }
            Event::SubagentCompleted {
                parent_session_id,
                child_session_id,
                success,
                summary,
            } => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Some(chat) = self.chats.get_mut(&parent_session_id) {
                    chat.subagents_dirty = true;
                    chat.background_subagents
                        .retain(|s| s.child_session_id != child_session_id);
                    let entry = chat
                        .subagents
                        .entry(child_session_id.clone())
                        .or_insert_with(|| crate::model::subagent::ChildLink {
                            session_id: child_session_id,
                            agent: None,
                            model: None,
                            status: crate::model::subagent::ChildStatus::Unknown,
                            summary: None,
                            started_at_ms: None,
                            ended_at_ms: None,
                        });
                    entry.status = if success {
                        crate::model::subagent::ChildStatus::Completed
                    } else {
                        crate::model::subagent::ChildStatus::Failed
                    };
                    if summary.is_some() {
                        entry.summary = summary;
                    }
                    entry.ended_at_ms = Some(now_ms);
                    after.rebuild.insert(parent_session_id);
                }
            }
            Event::ProcessStarted {
                session_id,
                process,
            } => {
                let pid = process.id.clone();
                self.note_process(&session_id, &pid, process.status == "running");
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    if chat.loading_processes {
                        chat.processes_stale = true;
                    }
                    chat.record_process(
                        process.tool_call_id.as_deref(),
                        &process.status,
                        process.exit_code,
                    );
                    chat.background_processes.retain(|p| p.id != process.id);
                    if process.status == "running" {
                        chat.background_processes.insert(
                            0,
                            crate::model::activity::BackgroundProcess::from_wire(&process),
                        );
                    }
                    crate::model::processes::upsert(&mut chat.processes, process);
                }
                self.note_process_log_changed(&session_id, &pid);
            }
            Event::ProcessFinished {
                session_id,
                process,
            } => {
                let pid = process.id.clone();
                self.note_process(&session_id, &pid, false);
                if let Some(chat) = self.chats.get_mut(&session_id) {
                    if chat.loading_processes {
                        chat.processes_stale = true;
                    }
                    chat.record_process(
                        process.tool_call_id.as_deref(),
                        &process.status,
                        process.exit_code,
                    );
                    chat.background_processes.retain(|p| p.id != process.id);
                    crate::model::processes::upsert(&mut chat.processes, process);
                }
                self.note_process_log_changed(&session_id, &pid);
            }
            Event::ProcessOutput {
                session_id,
                process_id,
                tail,
            } => {
                let stored = if let Some(chat) = self.chats.get_mut(&session_id) {
                    if chat.processes.tails.get(&process_id) == Some(&tail) {
                        false
                    } else {
                        chat.processes.tails.insert(process_id.clone(), tail);
                        true
                    }
                } else {
                    false
                };
                if stored {
                    self.note_process_log_changed(&session_id, &process_id);
                    let section_visible = self.overview.is_open("processes")
                        && self
                            .overview
                            .watching_bot()
                            .and_then(|id| self.bots.iter().find(|b| b.id == id))
                            .is_some_and(|b| b.session_id == session_id);
                    let viewer_visible = self
                        .process_log
                        .as_ref()
                        .is_some_and(|l| l.session_id == session_id && l.process_id == process_id);
                    if section_visible || viewer_visible {
                        after.changed = true;
                    }
                }
            }
            _ => {}
        }
    }
}

fn tool_started(
    step: &mut Message,
    call_id: String,
    tool_name: String,
    arguments: serde_json::Value,
) -> Option<String> {
    // A second report of the same call carries fuller arguments.
    if let Some(call) = step.tool_calls.iter_mut().find(|c| c.id == call_id) {
        if !arguments.is_null() && call.arguments != arguments {
            call.arguments = arguments;
            return Some(call_id);
        }
        return None;
    }
    step.tool_calls.push(ToolCall {
        id: call_id,
        tool_name,
        arguments,
        ..ToolCall::default()
    });
    None
}
