//! Reconstruct persisted transcript rows as provider-ready session history.

use std::collections::HashMap;

use mahcode_core::stored_output::strip_image_data_urls;
use mahcode_core::{Message, MessageId, Role, SessionId, ToolCall};

use crate::db::{Database, ToolCallRecord};
use crate::error::ServerError;

/// Reconstruct the provider context while retaining complete tool-call pairs.
/// A compaction checkpoint starts the context window; earlier rows stay in the
/// database for the visual transcript.
pub(crate) fn load_session_history(
    db: &Database,
    session_id: &SessionId,
) -> Result<Vec<Message>, ServerError> {
    load(db, session_id, true)
}

/// Like [`load_session_history`], but from the very first message, including
/// what earlier checkpoints replaced.
pub(crate) fn load_full_history(
    db: &Database,
    session_id: &SessionId,
) -> Result<Vec<Message>, ServerError> {
    load(db, session_id, false)
}

fn load(
    db: &Database,
    session_id: &SessionId,
    from_checkpoint: bool,
) -> Result<Vec<Message>, ServerError> {
    let all_records = db.list_messages(session_id)?;
    let tool_records = db.list_tool_calls(session_id)?;

    let start_idx = all_records
        .iter()
        .rposition(|r| {
            from_checkpoint
                && r.role == Role::System
                && r.content.starts_with("<conversation-checkpoint>")
        })
        .unwrap_or(0);
    let records = &all_records[start_idx..];

    let mut calls_by_message: HashMap<MessageId, Vec<ToolCallRecord>> = HashMap::new();
    for call in tool_records {
        if let Some(message_id) = call.message_id {
            calls_by_message.entry(message_id).or_default().push(call);
        }
    }

    let mut history = Vec::with_capacity(records.len());
    for (index, record) in records.iter().enumerate() {
        // Keep a persisted handoff until an assistant reply proves it was used.
        if is_compaction_continuation(&record.content)
            && records[index + 1..]
                .iter()
                .any(|later| later.role == Role::Assistant)
        {
            continue;
        }
        if record.role == Role::Tool {
            continue;
        }

        let message_calls = calls_by_message.remove(&record.id).unwrap_or_default();
        let mut tool_calls = Vec::with_capacity(message_calls.len());
        let mut tool_messages = Vec::with_capacity(message_calls.len());
        let prefix = format!("{}:", record.id);
        for call in message_calls {
            let call_id = call
                .id
                .strip_prefix(&prefix)
                .unwrap_or(&call.id)
                .to_string();
            tool_calls.push(ToolCall {
                id: call_id.clone(),
                name: call.tool_name,
                arguments: call.arguments,
            });
            let output = call
                .result
                .unwrap_or_else(|| "Interactive prompt presented to user.".to_string());
            let output = strip_image_data_urls(&output);
            tool_messages.push(Message::tool(
                record.session_id,
                &call_id,
                output,
                call.is_error,
            ));
        }

        history.push(Message {
            id: record.id,
            session_id: record.session_id,
            role: record.role,
            content: record.content.clone(),
            tool_calls,
            tool_results: Vec::new(),
            thinking: record.thinking.clone(),
            token_usage: record.token_usage,
            created_at: record.created_at,
        });
        history.extend(tool_messages);
    }
    Ok(history)
}

pub(crate) fn is_compaction_continuation(content: &str) -> bool {
    content.starts_with("Automatic context compaction occurred.")
        || content.starts_with("Manual context compaction just completed.")
}
