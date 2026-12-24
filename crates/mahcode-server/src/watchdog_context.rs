//! Bounded, flattened transcript snapshots for watchdog evaluations.

use mahcode_core::stored_output::strip_image_data_urls;
use mahcode_core::{Message, MessageId, SessionId};

use crate::{Database, ServerError};

const MAX_SNAPSHOT_BYTES: usize = 64 * 1024;
const MAX_MESSAGE_BYTES: usize = 12 * 1024;

/// Build a chronological transcript snapshot without stored thinking blocks.
///
/// Tool calls remain attached to their originating assistant row, so this
/// representation cannot begin with an orphaned provider tool result.
pub(crate) fn transcript_snapshot(
    db: &Database,
    session_id: SessionId,
    limit: usize,
) -> Result<Message, ServerError> {
    let messages = db.list_messages(&session_id)?;
    let start = messages.len().saturating_sub(limit.max(1));
    let selected = &messages[start..];
    let mut body = String::from("<watchdog-transcript untrusted=\"true\">\n");
    let mut recent_records = Vec::new();
    let mut included_bytes = 0;
    for message in selected.iter().rev() {
        let mut record = String::new();
        let role = match message.role {
            mahcode_core::Role::System => "system",
            mahcode_core::Role::User => "user",
            mahcode_core::Role::Assistant => "assistant",
            mahcode_core::Role::Tool => "tool",
        };
        let content = strip_image_data_urls(&message.content);
        append_bounded(&mut record, &format!("[{role}] {content}\n"), MAX_MESSAGE_BYTES);
        for call in &message.tool_calls {
            let result = strip_image_data_urls(call.result.as_deref().unwrap_or("still running or unavailable"));
            let remaining_message_bytes = MAX_MESSAGE_BYTES.saturating_sub(record.len());
            append_bounded(
                &mut record,
                &format!(
                    "[tool {} args={}] {}{}\n",
                    call.tool_name,
                    call.arguments,
                    if call.is_error { "ERROR: " } else { "" },
                    result
                ),
                remaining_message_bytes,
            );
        }
        if body.len() + included_bytes + record.len() > MAX_SNAPSHOT_BYTES.saturating_sub(128) {
            break;
        }
        included_bytes += record.len();
        recent_records.push(record);
    }
    let omitted = messages.len().saturating_sub(recent_records.len());
    if omitted > 0 {
        body.push_str(&format!("[Earlier transcript omitted: {omitted} messages]\n"));
    }
    for record in recent_records.into_iter().rev() {
        body.push_str(&record);
    }
    if body.len() >= MAX_SNAPSHOT_BYTES {
        let mut end = MAX_SNAPSHOT_BYTES.saturating_sub(64);
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        body.truncate(end);
        body.push_str("\n[Transcript snapshot truncated by byte limit]\n");
    }
    body.push_str("</watchdog-transcript>");
    let mut snapshot = Message::user(session_id, body);
    // The snapshot is an evaluation input, not a persisted transcript entry.
    // Give it a stable synthetic identity that cannot collide with stored rows.
    snapshot.id = MessageId::new();
    Ok(snapshot)
}

fn append_bounded(output: &mut String, content: &str, limit: usize) {
    if output.len() >= MAX_SNAPSHOT_BYTES {
        return;
    }
    let remaining = MAX_SNAPSHOT_BYTES.saturating_sub(output.len());
    let local_limit = limit.min(remaining);
    let mut end = content.len().min(local_limit);
    while !content.is_char_boundary(end) {
        end -= 1;
    }
    output.push_str(&content[..end]);
    if end < content.len() {
        output.push_str("…[message truncated]\n");
    }
}

#[cfg(test)]
#[path = "watchdog_context_tests.rs"]
mod tests;
