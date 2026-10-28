//! OpenCode-style context compaction turn dispatcher for `mahcode-server`.
//!
//! [`dispatch_compact`] handles [`ClientCommand::Compact`](crate::ws::ClientCommand::Compact)
//! (triggered by `/compact` in the TUI): it streams reasoning (`ThinkingDelta`)
//! and the synthesized Markdown summary (`TokenDelta`) live to the client,
//! persists the visual assistant message and a `<conversation-checkpoint>`
//! system anchor to SQLite (so future LLM turns start from the compacted
//! checkpoint while the user's visual scrollback history remains intact), and
//! emits [`SystemEvent::CompactionCompleted`] with recalculated token counts.

use std::time::Instant;

use futures_util::StreamExt;
use mahcode_agent::{compactor::ContextCompactor, runner::CancellationToken};
use mahcode_core::{Message, MessageId, SessionId, SessionStatus, SystemEvent, TokenUsage};
use mahcode_provider::{CompletionRequest, StreamChunk};

use crate::AppState;
use crate::dispatch::{
    load_or_create_session, load_session_history, publish_error, resolve_configured_model,
    resolve_provider_for_model,
};

/// System prompt used when streaming an OpenCode-style context compaction turn.
const COMPACTION_SYSTEM_PROMPT: &str = concat!(
    "You are a context compaction engine for mahcode.\n",
    "Summarize the preceding conversation into a structured Markdown checkpoint with these sections:\n",
    "### Objective & Current Goal\n",
    "Brief summary of the user's primary goal and current request.\n",
    "### Constraints & Technical Decisions\n",
    "Key architectural decisions, user preferences, and constraints established.\n",
    "### Completed Work & Key Files\n",
    "Files inspected or modified, commands run, and verified outcomes.\n",
    "### Active State & Next Steps\n",
    "Current in-flight state, remaining work, or open questions.\n\n",
    "Do NOT call any tools. Output clean Markdown directly (do not wrap in XML tags)."
);

/// Execute an OpenCode-style context compaction turn triggered by `/compact`.
///
/// Streams reasoning (`ThinkingDelta`) and the synthesized compaction summary
/// (`TokenDelta`) live to the TUI, persists the visual assistant summary and
/// a `<conversation-checkpoint>` system anchor to SQLite (so future LLM turns
/// start from the compacted checkpoint while the user's visual scrollback
/// history remains intact), and emits [`SystemEvent::CompactionCompleted`] with
/// recalculated token counts.
pub async fn dispatch_compact(state: AppState, session_id: SessionId, model: Option<String>) {
    let selected_model_id = match resolve_configured_model(&state, model.as_deref()) {
        Ok(id) => id,
        Err(error) => {
            publish_error(&state.event_bus, session_id, error.to_string());
            return;
        }
    };
    if let Err(error) = load_or_create_session(&state, session_id, "Compacted Session") {
        publish_error(
            &state.event_bus,
            session_id,
            format!("failed to load session for compaction: {error}"),
        );
        return;
    }

    let history = match load_session_history(&state.db, &session_id) {
        Ok(messages) => messages,
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to read message history: {error}"),
            );
            return;
        }
    };

    let _ = state
        .db
        .update_session_status(&session_id, SessionStatus::Running);
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Running,
    });

    let turn_start = Instant::now();
    let message_id = MessageId::new();

    if history.is_empty() {
        let _ = state.event_bus.publish(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: "No conversation history to compact yet.".to_string(),
        });
        let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
            session_id,
            duration_ms: turn_start.elapsed().as_millis() as u64,
        });
        let _ = state
            .db
            .update_session_status(&session_id, SessionStatus::Idle);
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Idle,
        });
        return;
    }

    let cancel_token = CancellationToken::new();
    {
        let mut map = state
            .active_cancellations
            .write()
            .expect("cancellation map lock poisoned");
        map.insert(session_id, cancel_token.clone());
    }

    let original_message_count = history.len();
    let tokens_before = ContextCompactor::estimate_tokens(&history);

    let provider = resolve_provider_for_model(&state, &selected_model_id);
    let normalized_model = selected_model_id
        .split_once('/')
        .expect("configured model IDs were validated")
        .1
        .to_string();

    let mut request_messages = Vec::with_capacity(history.len() + 2);
    request_messages.push(Message::system(session_id, COMPACTION_SYSTEM_PROMPT));
    request_messages.extend(history);
    request_messages.push(Message::user(
        session_id,
        "Summarize our conversation so far into the structured Markdown compaction checkpoint.",
    ));

    let request = CompletionRequest::new(normalized_model, request_messages);

    let mut summary_buf = String::new();
    let mut thinking_buf = String::new();
    let mut stream_err: Option<String> = None;
    let mut cancelled = false;

    match provider.stream(&request).await {
        Ok(mut stream) => {
            while let Some(chunk) = stream.next().await {
                if cancel_token.is_cancelled() {
                    cancelled = true;
                    break;
                }
                match chunk {
                    Ok(StreamChunk::Thinking(delta)) => {
                        if !delta.is_empty() {
                            thinking_buf.push_str(&delta);
                            let _ = state.event_bus.publish(SystemEvent::ThinkingDelta {
                                session_id,
                                message_id,
                                delta,
                            });
                        }
                    }
                    Ok(StreamChunk::Content(delta)) => {
                        if !delta.is_empty() {
                            summary_buf.push_str(&delta);
                            let _ = state.event_bus.publish(SystemEvent::TokenDelta {
                                session_id,
                                message_id,
                                delta,
                            });
                        }
                    }
                    Ok(StreamChunk::Done(_)) => break,
                    Ok(_) => {}
                    Err(err) => {
                        stream_err = Some(err.to_string());
                        break;
                    }
                }
            }
        }
        Err(err) => {
            stream_err = Some(err.to_string());
        }
    }

    {
        let mut map = state
            .active_cancellations
            .write()
            .expect("cancellation map lock poisoned");
        map.remove(&session_id);
    }

    if let Some(err) = stream_err {
        let _ = state
            .db
            .update_session_status(&session_id, SessionStatus::Faulted);
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Faulted,
        });
        publish_error(
            &state.event_bus,
            session_id,
            format!("compaction failed: {err}"),
        );
        return;
    }

    if !cancelled && !summary_buf.trim().is_empty() {
        let clean_summary = summary_buf
            .trim()
            .strip_prefix("<conversation-checkpoint>")
            .unwrap_or(summary_buf.trim())
            .strip_suffix("</conversation-checkpoint>")
            .unwrap_or(summary_buf.trim())
            .trim()
            .to_string();

        let checkpoint =
            format!("<conversation-checkpoint>\n{clean_summary}\n</conversation-checkpoint>");
        let checkpoint_sys_msg = Message::system(session_id, checkpoint.clone());
        let tokens_after = ContextCompactor::estimate_tokens(&[checkpoint_sys_msg]);

        // 1. Persist the visual Assistant compaction message (with thinking trace)
        //    so reloading the session later keeps the summary visible in the transcript.
        let mut visual_msg = Message::assistant(session_id, clean_summary);
        visual_msg.id = message_id;
        if !thinking_buf.trim().is_empty() {
            visual_msg.thinking = Some(thinking_buf);
        }
        let _ = state.db.insert_message(&visual_msg);

        // 2. Persist the System `<conversation-checkpoint>` anchor immediately after
        //    so `load_session_history` starts from this checkpoint on subsequent turns
        //    and `populate_transcript_from_messages` resets `session_token_usage`.
        let mut sys_msg = Message::system(session_id, checkpoint);
        sys_msg.token_usage = Some(TokenUsage {
            input_tokens: tokens_after as u64,
            output_tokens: 0,
            reasoning_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        });
        let _ = state.db.insert_message(&sys_msg);

        let _ = state.event_bus.publish(SystemEvent::CompactionCompleted {
            session_id,
            original_message_count,
            compacted_message_count: 1,
            tokens_before,
            tokens_after,
        });
    }

    let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
        session_id,
        duration_ms: turn_start.elapsed().as_millis() as u64,
    });
    let _ = state
        .db
        .update_session_status(&session_id, SessionStatus::Idle);
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Idle,
    });
}
