//! Data structures and UTF-8-safe text helpers for live compaction inspection.

use mahcode_core::event::ModelRetry;
use mahcode_core::Role;
use serde::{Deserialize, Serialize};

pub(crate) const RETENTION_MS: i64 = 5 * 60 * 1000;
pub(crate) const MAX_ENTRIES: usize = 32;
pub(crate) const MAX_PREV_CHECKPOINT_CHARS: usize = 8_000;
pub(crate) const MAX_MESSAGE_PREVIEW_CHARS: usize = 300;
pub(crate) const MAX_OLDER_MESSAGES: usize = 120;
pub(crate) const MAX_THINKING_BYTES: usize = 64 * 1024;
pub(crate) const MAX_OUTPUT_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionLiveStatus {
    Running,
    Completed,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionLiveStage {
    Waiting,
    Reading,
    Thinking,
    Writing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionInputItem {
    pub role: String,
    pub chars: usize,
    pub preview: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionLiveInput {
    pub total_messages: usize,
    pub older_message_count: usize,
    pub kept_tail_count: usize,
    pub kept_turns: usize,
    pub tokens_before: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens_before: Option<i64>,
    pub has_previous_checkpoint: bool,
    pub previous_checkpoint_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_checkpoint_preview: Option<String>,
    pub input_chars: usize,
    pub older_messages: Vec<CompactionInputItem>,
    pub omitted_messages: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionLiveSnapshot {
    #[serde(default)]
    pub seq: u64,
    pub active: bool,
    pub status: CompactionLiveStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub started_at_ms: i64,
    pub elapsed_ms: u64,
    pub stage: CompactionLiveStage,
    pub queued: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<ModelRetry>,
    pub attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_retry_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<CompactionLiveInput>,
    pub thinking_text: String,
    pub thinking_chars: usize,
    pub thinking_truncated: bool,
    pub output_text: String,
    pub output_chars: usize,
    pub output_truncated: bool,
    pub words: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_after: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted_message_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Optional split metadata supplied by `compact_session_inner` before
/// `summarize_older` builds the prompt.
#[derive(Debug, Clone, Default)]
pub(crate) struct InputMeta {
    pub total_messages: usize,
    pub kept_tail_count: usize,
    pub kept_turns: usize,
    pub tokens_before: usize,
    pub context_tokens_before: Option<i64>,
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

pub(crate) fn append_capped(
    buf: &mut String,
    total_chars: &mut usize,
    truncated: &mut bool,
    delta: &str,
    max_bytes: usize,
) {
    *total_chars += delta.chars().count();
    if *truncated {
        return;
    }
    let remaining = max_bytes.saturating_sub(buf.len());
    if delta.len() <= remaining {
        buf.push_str(delta);
        return;
    }
    let mut end = remaining;
    while end > 0 && !delta.is_char_boundary(end) {
        end -= 1;
    }
    if end > 0 {
        buf.push_str(&delta[..end]);
    }
    *truncated = true;
}

pub(crate) fn replace_capped(text: &str, max_bytes: usize) -> (String, usize, bool) {
    let total_chars = text.chars().count();
    if text.len() <= max_bytes {
        return (text.to_string(), total_chars, false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), total_chars, true)
}

pub(crate) fn count_words(text: &str) -> usize {
    text.split_whitespace().count()
}

pub(crate) fn role_label(role: &Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    }
}
