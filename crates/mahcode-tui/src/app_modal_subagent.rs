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
                    card: crate::widgets::ToolCardState {
                        tool_name: tool_name.clone(),
                        arguments: arguments.clone().unwrap_or(serde_json::Value::Null),
                        ..Default::default()
                    },
                });
            }
            refresh_child_pending(view);
        }
        SystemEvent::ToolCompleted {
            call_id,
            is_error,
            output,
            ..
        } => {
            if let Some(pending) = &mut view.pending_assistant {
                if let Some(tool) = pending.tools.iter_mut().find(|t| &t.call_id == call_id) {
                    tool.card.is_error = *is_error;
                    tool.card.completed = true;
                    if let Some(out) = output {
                        tool.card.output = Some(out.clone());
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
        _ => {}
    }
    true
}
