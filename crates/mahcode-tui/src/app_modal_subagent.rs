//! Subagent event routing and card completion helpers for [`App`].

use mahcode_core::{MessageId, SessionId, SystemEvent};

use crate::TranscriptItem;
use crate::app::App;

pub(super) fn finish_subagent_card(app: &mut App, child_session_id: SessionId, success: bool) {
    let updated_pending = app.pending_assistant.as_mut().is_some_and(|pending| {
        if let Some(tool) = pending
            .tools
            .iter_mut()
            .find(|tool| tool.card.subagent_session_id == Some(child_session_id))
        {
            tool.card.completed = true;
            tool.card.is_error = !success;
            tool.card.finish_subagent_timer();
            true
        } else {
            false
        }
    });
    if updated_pending {
        app.refresh_pending();
        return;
    }

    for (index, item) in app.transcript.items().iter().enumerate() {
        let TranscriptItem::Assistant { tools, .. } = item else {
            continue;
        };
        if !tools
            .iter()
            .any(|tool| tool.subagent_session_id == Some(child_session_id))
        {
            continue;
        }
        let mut updated = item.clone();
        if let TranscriptItem::Assistant { tools, .. } = &mut updated {
            for tool in tools {
                if tool.subagent_session_id == Some(child_session_id) {
                    tool.completed = true;
                    tool.is_error = !success;
                    tool.finish_subagent_timer();
                }
            }
        }
        app.transcript.replace_at(index, updated);
        break;
    }
}

/// Routes live streaming events (`ThinkingDelta`, `TokenDelta`, `ToolStarted`,
/// `ToolCompleted`, `StepProgress`, `TurnCompleted`) belonging to a tracked
/// child subagent into its [`crate::app::SubagentViewState`]. Returns `true` when
/// the event belonged to a child subagent and was consumed.
pub(crate) fn handle_subagent_event(app: &mut App, event: &SystemEvent) -> bool {
    let Some(sid) = crate::app::event_session_id(event) else {
        return false;
    };
    if Some(sid) == app.active_session_id {
        return false;
    }
    if !app.subagents.iter().any(|s| s.session_id == sid) {
        return false;
    }
    match event {
        SystemEvent::CompactionStarted { .. } => {
            app.subagent_views.entry(sid).or_default();
            app.append_compaction_divider(sid, "--- Compaction Started ---");
            return true;
        }
        SystemEvent::CompactionCompleted { .. } => {
            app.subagent_views.entry(sid).or_default();
            app.append_compaction_divider(sid, "--- Compaction Completed ---");
            return true;
        }
        _ => {}
    }
    let view = app.subagent_views.entry(sid).or_default();
    let ensure_child_pending = |view: &mut crate::app::SubagentViewState, message_id: MessageId| {
        if view
            .pending_assistant
            .as_ref()
            .map(|p| p.message_id != message_id)
            .unwrap_or(true)
        {
            if let Some(prev) = view.pending_assistant.as_mut() {
                if let Some(thinking) = prev.thinking.take() {
                    prev.thinking = Some(thinking.finish());
                }
                let item = TranscriptItem::Assistant {
                    content: prev.content.clone(),
                    thinking: prev.thinking.clone(),
                    tools: prev.tools.iter().map(|t| t.card.clone()).collect(),
                    duration: None,
                };
                view.transcript.replace_at(prev.transcript_index, item);
            }
            let idx = view.transcript.push(TranscriptItem::Assistant {
                content: String::new(),
                thinking: None,
                tools: Vec::new(),
                duration: None,
            });
            view.pending_assistant = Some(crate::app::PendingAssistant {
                message_id,
                content: String::new(),
                thinking: None,
                tools: Vec::new(),
                transcript_index: idx,
                started_at: std::time::Instant::now(),
            });
        }
    };
    let refresh_child_pending = |view: &mut crate::app::SubagentViewState| {
        if let Some(pending) = &view.pending_assistant {
            let item = TranscriptItem::Assistant {
                content: pending.content.clone(),
                thinking: pending.thinking.clone(),
                tools: pending.tools.iter().map(|t| t.card.clone()).collect(),
                duration: None,
            };
            view.transcript.replace_at(pending.transcript_index, item);
        }
    };

    match event {
        SystemEvent::ThinkingDelta {
            message_id, delta, ..
        } => {
            ensure_child_pending(view, *message_id);
            if let Some(pending) = &mut view.pending_assistant {
                match &mut pending.thinking {
                    Some(thinking) => thinking.thinking.push_str(delta),
                    None => {
                        pending.thinking = Some(crate::widgets::ThinkingState::new(delta.clone()))
                    }
                }
            }
            refresh_child_pending(view);
        }
        SystemEvent::TokenDelta {
            message_id, delta, ..
        } => {
            if !delta.is_empty() {
                ensure_child_pending(view, *message_id);
                if let Some(pending) = &mut view.pending_assistant {
                    pending.thinking = match pending.thinking.take() {
                        Some(t) if t.is_active => Some(t.finish()),
                        other => other,
                    };
                    pending.content.push_str(delta);
                }
                refresh_child_pending(view);
            }
        }
        SystemEvent::ToolStarted {
            message_id,
            call_id,
            tool_name,
            arguments,
            ..
        } => {
            ensure_child_pending(view, *message_id);
            if let Some(pending) = &mut view.pending_assistant {
                pending.thinking = match pending.thinking.take() {
                    Some(t) if t.is_active => Some(t.finish()),
                    other => other,
                };
                pending.tools.push(crate::app::PendingTool {
                    call_id: call_id.clone(),
                    card: {
                        let (tool_name, arguments) = crate::widgets::canonical_tool(
                            tool_name.clone(),
                            arguments.clone().unwrap_or(serde_json::Value::Null),
                        );
                        crate::widgets::ToolCardState { tool_name, arguments, ..Default::default() }
                    },
                });
            }
            refresh_child_pending(view);
        }
        SystemEvent::ToolCompleted {
            call_id,
            is_error,
            output,
            images,
            ..
        } => {
            if let Some(pending) = &mut view.pending_assistant {
                if let Some(tool) = pending.tools.iter_mut().find(|t| &t.call_id == call_id) {
                    tool.card.is_error = *is_error;
                    tool.card.completed = true;
                    if let Some(out) = output {
                        tool.card.output = Some(out.clone());
                    }
                    if !images.is_empty() {
                        tool.card.images = images.clone();
                    }
                }
            }
            refresh_child_pending(view);
        }
        SystemEvent::StepProgress { token_usage, .. } => {
            view.current_prompt_input_tokens = Some(token_usage.input_tokens);
            view.token_usage.input_tokens = view
                .token_usage
                .input_tokens
                .saturating_add(token_usage.input_tokens);
            view.token_usage.output_tokens = view
                .token_usage
                .output_tokens
                .saturating_add(token_usage.output_tokens);
            view.token_usage.reasoning_tokens = view
                .token_usage
                .reasoning_tokens
                .saturating_add(token_usage.reasoning_tokens);
        }
        SystemEvent::TurnCompleted { .. } => {
            view.is_running = false;
            view.history_loaded = false;
            if let Some(pending) = view.pending_assistant.take() {
                let thinking = pending.thinking.map(|t| t.finish());
                let item = TranscriptItem::Assistant {
                    content: pending.content,
                    thinking,
                    tools: pending.tools.into_iter().map(|t| t.card).collect(),
                    duration: Some(pending.started_at.elapsed()),
                };
                view.transcript.replace_at(pending.transcript_index, item);
            }
        }
        SystemEvent::ErrorOccurred { message, .. } => {
            view.is_running = false;
            view.transcript
                .push(TranscriptItem::System(format!("Error: {message}")));
        }
        SystemEvent::SessionStatusChanged { status, .. } => {
            if *status == mahcode_core::SessionStatus::Running {
                if let Some(entry) = app.subagents.iter_mut().find(|s| s.session_id == sid) {
                    entry.status = "running".to_string();
                }
                super::resume::reset_resumed_subagent_card(app, sid);
                super::resume::mark_subagent_running(app, sid, None, None);
            } else {
                let status_str = format!("{status:?}").to_lowercase();
                if let Some(entry) = app.subagents.iter_mut().find(|s| s.session_id == sid) {
                    entry.status = status_str;
                }
                if let Some(view) = app.subagent_views.get_mut(&sid) {
                    view.is_running = false;
                    view.mark_status_updated_now();
                }
            }
        }
        _ => {}
    }
    true
}

/// Records a newly spawned child subagent and initializes its view-only
/// transcript with the delegated task prompt when available.
pub(crate) fn record_subagent_spawned(
    app: &mut App,
    child_session_id: SessionId,
    agent: String,
    model_id: Option<String>,
    call_id: Option<&str>,
) {
    if let Some(existing) = app
        .subagents
        .iter_mut()
        .find(|entry| entry.session_id == child_session_id)
    {
        existing.agent.clone_from(&agent);
        existing.status = "running".to_string();
    } else {
        app.subagents.push(crate::app::SubagentInfo {
            session_id: child_session_id,
            agent: agent.clone(),
            status: "running".to_string(),
        });
    }
    let mut prompt_text = None;
    let mut card_linked = false;
    if let Some(pending) = &mut app.pending_assistant {
        if let Some(call_id) = call_id {
            if let Some(tool) = pending
                .tools
                .iter_mut()
                .find(|tool| tool.call_id == call_id)
            {
                tool.card.subagent_session_id = Some(child_session_id);
                prompt_text = tool.card.subagent_prompt().map(str::to_string);
                card_linked = true;
            }
        }
    }
    if card_linked {
        // The pending assistant is mirrored into the transcript for rendering
        // and mouse hit testing. Refresh it so clicks carry this child ID.
        app.refresh_pending();
    }
    if let Some(model_id) = model_id.as_ref() {
        let mut pending_model_updated = false;
        if let Some(pending) = &mut app.pending_assistant {
            if let Some(tool) = pending
                .tools
                .iter_mut()
                .find(|tool| tool.card.subagent_session_id == Some(child_session_id))
            {
                tool.card.subagent_model_id = Some(model_id.clone());
                pending_model_updated = true;
            }
        }
        if pending_model_updated {
            app.refresh_pending();
        }
        for (index, item) in app.transcript.items().iter().enumerate() {
            let TranscriptItem::Assistant { tools, .. } = item else {
                continue;
            };
            if !tools
                .iter()
                .any(|tool| tool.subagent_session_id == Some(child_session_id))
            {
                continue;
            }
            let mut item = item.clone();
            if let TranscriptItem::Assistant { tools, .. } = &mut item {
                for tool in tools {
                    if tool.subagent_session_id == Some(child_session_id) {
                        tool.subagent_model_id = Some(model_id.clone());
                    }
                }
            }
            app.transcript.replace_at(index, item);
            break;
        }
    }
    super::resume::reset_resumed_subagent_card(app, child_session_id);
    super::resume::mark_subagent_running(app, child_session_id, model_id, prompt_text);
}

pub(crate) fn record_subagent_completed(
    app: &mut App,
    child_session_id: SessionId,
    success: bool,
) {
    if let Some(agent) = app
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
    if let Some(view) = app.subagent_views.get_mut(&child_session_id) {
        view.mark_status_updated_now();
        view.finalize_stream();
    }
    finish_subagent_card(app, child_session_id, success);
}
