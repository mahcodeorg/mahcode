//! In-memory registry of live compaction state per session.
//!
//! Keeps running entries and briefly retains finished entries so a modal that is
//! open or opened right as compaction completes still displays the full input,
//! thinking trace, and resulting summary.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use chrono::Utc;
use mahcode_agent::utility::RetryNotice;
use mahcode_core::event::ModelRetry;
use mahcode_core::{Message, SessionId};

#[path = "compaction_live_types.rs"]
mod types;
pub use types::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus,
};
pub(crate) use types::{
    InputMeta, MAX_ENTRIES, MAX_MESSAGE_PREVIEW_CHARS, MAX_OLDER_MESSAGES, MAX_OUTPUT_BYTES,
    MAX_PREV_CHECKPOINT_CHARS, MAX_THINKING_BYTES, RETENTION_MS, append_capped, count_words,
    replace_capped, role_label, truncate_chars,
};

#[derive(Debug, Clone)]
struct LiveEntry {
    snapshot: CompactionLiveSnapshot,
    meta: Option<InputMeta>,
    finished_at_ms: Option<i64>,
    in_word: bool,
}

impl LiveEntry {
    fn new(now_ms: i64) -> Self {
        Self {
            snapshot: CompactionLiveSnapshot {
                seq: 1,
                active: true,
                status: CompactionLiveStatus::Running,
                model: None,
                started_at_ms: now_ms,
                elapsed_ms: 0,
                stage: CompactionLiveStage::Reading,
                queued: false,
                retry: None,
                attempt: 1,
                quality_retry_reason: None,
                input: None,
                thinking_text: String::new(),
                thinking_chars: 0,
                thinking_truncated: false,
                output_text: String::new(),
                output_chars: 0,
                output_truncated: false,
                words: 0,
                tokens_after: None,
                compacted_message_count: None,
                error: None,
            },
            meta: None,
            finished_at_ms: None,
            in_word: false,
        }
    }

    fn bump_seq(&mut self) {
        self.snapshot.seq = self.snapshot.seq.saturating_add(1);
    }

    fn reset_buffers(&mut self) {
        self.snapshot.thinking_text.clear();
        self.snapshot.thinking_chars = 0;
        self.snapshot.thinking_truncated = false;
        self.snapshot.output_text.clear();
        self.snapshot.output_chars = 0;
        self.snapshot.output_truncated = false;
        self.snapshot.words = 0;
        self.in_word = false;
    }

    fn count_words(&mut self, delta: &str) {
        for c in delta.chars() {
            let part_of_word = !c.is_whitespace();
            if part_of_word && !self.in_word {
                self.snapshot.words += 1;
            }
            self.in_word = part_of_word;
        }
    }

    fn inferred_stage(&self) -> CompactionLiveStage {
        if self.snapshot.queued {
            CompactionLiveStage::Waiting
        } else if self.snapshot.output_chars > 0 {
            CompactionLiveStage::Writing
        } else if self.snapshot.thinking_chars > 0 {
            CompactionLiveStage::Thinking
        } else {
            CompactionLiveStage::Reading
        }
    }

    fn to_snapshot(&self, now_ms: i64) -> CompactionLiveSnapshot {
        let mut snap = self.snapshot.clone();
        let end = self.finished_at_ms.unwrap_or(now_ms);
        snap.elapsed_ms = (end - snap.started_at_ms).max(0) as u64;
        snap
    }
}

static LIVE_COMPACTIONS: LazyLock<RwLock<HashMap<SessionId, LiveEntry>>> =
    LazyLock::new(RwLock::default);

fn prune(map: &mut HashMap<SessionId, LiveEntry>, now_ms: i64) {
    map.retain(|_, entry| match entry.finished_at_ms {
        Some(done_at) => now_ms.saturating_sub(done_at) < RETENTION_MS,
        None => true,
    });
    while map.len() > MAX_ENTRIES {
        let victim = map
            .iter()
            .filter(|(_, e)| e.finished_at_ms.is_some())
            .min_by_key(|(_, e)| e.finished_at_ms.unwrap_or(i64::MAX))
            .or_else(|| map.iter().min_by_key(|(_, e)| e.snapshot.started_at_ms))
            .map(|(id, _)| *id);
        match victim {
            Some(id) => {
                map.remove(&id);
            }
            None => break,
        }
    }
}

pub(crate) fn start(session_id: SessionId) {
    let now_ms = Utc::now().timestamp_millis();
    if let Ok(mut map) = LIVE_COMPACTIONS.write() {
        prune(&mut map, now_ms);
        map.insert(session_id, LiveEntry::new(now_ms));
        prune(&mut map, now_ms);
    }
}

pub(crate) fn set_input_meta(session_id: SessionId, meta: InputMeta) {
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        entry.meta = Some(meta);
    }
}

pub(crate) fn set_input(
    session_id: SessionId,
    model: String,
    previous: Option<&str>,
    older_bounded: &[Message],
    input_chars: usize,
) {
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        let meta = entry.meta.clone().unwrap_or(InputMeta {
            total_messages: older_bounded.len(),
            ..Default::default()
        });
        let trimmed_prev = previous.map(str::trim).filter(|s| !s.is_empty());
        let has_previous_checkpoint = trimmed_prev.is_some();
        let previous_checkpoint_chars = trimmed_prev.map_or(0, |s| s.chars().count());
        let previous_checkpoint_preview =
            trimmed_prev.map(|s| truncate_chars(s, MAX_PREV_CHECKPOINT_CHARS));

        let omitted_messages = older_bounded.len().saturating_sub(MAX_OLDER_MESSAGES);
        let older_messages = older_bounded
            .iter()
            .take(MAX_OLDER_MESSAGES)
            .map(|msg| CompactionInputItem {
                role: role_label(&msg.role).to_string(),
                chars: msg.content.chars().count(),
                preview: truncate_chars(&msg.content, MAX_MESSAGE_PREVIEW_CHARS),
                created_at: msg.created_at.timestamp_millis(),
            })
            .collect();

        entry.snapshot.model = Some(model);
        entry.snapshot.input = Some(CompactionLiveInput {
            total_messages: meta.total_messages,
            older_message_count: older_bounded.len(),
            kept_tail_count: meta.kept_tail_count,
            kept_turns: meta.kept_turns,
            tokens_before: meta.tokens_before,
            context_tokens_before: meta.context_tokens_before,
            has_previous_checkpoint,
            previous_checkpoint_chars,
            previous_checkpoint_preview,
            input_chars,
            older_messages,
            omitted_messages,
        });
        entry.bump_seq();
    }
}

pub(crate) fn push_thinking(session_id: SessionId, delta: &str) {
    if delta.is_empty() {
        return;
    }
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        if !entry.snapshot.active {
            return;
        }
        entry.snapshot.queued = false;
        entry.snapshot.retry = None;
        append_capped(
            &mut entry.snapshot.thinking_text,
            &mut entry.snapshot.thinking_chars,
            &mut entry.snapshot.thinking_truncated,
            delta,
            MAX_THINKING_BYTES,
        );
        if entry.snapshot.stage != CompactionLiveStage::Writing {
            entry.snapshot.stage = CompactionLiveStage::Thinking;
        }
        entry.bump_seq();
    }
}

pub(crate) fn push_output(session_id: SessionId, delta: &str) {
    if delta.is_empty() {
        return;
    }
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        if !entry.snapshot.active {
            return;
        }
        entry.snapshot.queued = false;
        entry.snapshot.retry = None;
        append_capped(
            &mut entry.snapshot.output_text,
            &mut entry.snapshot.output_chars,
            &mut entry.snapshot.output_truncated,
            delta,
            MAX_OUTPUT_BYTES,
        );
        entry.count_words(delta);
        entry.snapshot.stage = CompactionLiveStage::Writing;
        entry.bump_seq();
    }
}

pub(crate) fn set_queued(session_id: SessionId, queued: bool) {
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        if !entry.snapshot.active {
            return;
        }
        entry.snapshot.queued = queued;
        entry.snapshot.stage = entry.inferred_stage();
        entry.bump_seq();
    }
}

pub(crate) fn set_retry(session_id: SessionId, notice: &RetryNotice) {
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        if !entry.snapshot.active {
            return;
        }
        if notice.discard {
            entry.reset_buffers();
            entry.snapshot.stage = CompactionLiveStage::Reading;
        }
        entry.snapshot.queued = false;
        entry.snapshot.retry = Some(ModelRetry {
            attempt: notice.attempt,
            max_retries: notice.max_retries,
            retry_in_seconds: notice.retry_in_seconds,
            error: notice.error.clone(),
        });
        entry.bump_seq();
    }
}

pub(crate) fn start_quality_retry(session_id: SessionId, reason: &str) {
    if let Ok(mut map) = LIVE_COMPACTIONS.write()
        && let Some(entry) = map.get_mut(&session_id)
    {
        if !entry.snapshot.active {
            return;
        }
        entry.snapshot.attempt += 1;
        entry.snapshot.quality_retry_reason = Some(truncate_chars(reason.trim(), 500));
        entry.snapshot.queued = false;
        entry.snapshot.retry = None;
        entry.reset_buffers();
        entry.snapshot.stage = CompactionLiveStage::Reading;
        entry.bump_seq();
    }
}

pub(crate) fn finish(
    session_id: SessionId,
    tokens_after: usize,
    compacted_message_count: usize,
    final_summary: &str,
) {
    let now_ms = Utc::now().timestamp_millis();
    if let Ok(mut map) = LIVE_COMPACTIONS.write() {
        if let Some(entry) = map.get_mut(&session_id) {
            entry.snapshot.active = false;
            entry.snapshot.status = CompactionLiveStatus::Completed;
            entry.snapshot.queued = false;
            entry.snapshot.retry = None;
            entry.snapshot.tokens_after = Some(tokens_after);
            entry.snapshot.compacted_message_count = Some(compacted_message_count);
            let (text, chars, truncated) = replace_capped(final_summary, MAX_OUTPUT_BYTES);
            entry.snapshot.output_text = text;
            entry.snapshot.output_chars = chars;
            entry.snapshot.output_truncated = truncated;
            entry.snapshot.words = count_words(final_summary);
            entry.finished_at_ms = Some(now_ms);
            entry.bump_seq();
        }
        prune(&mut map, now_ms);
    }
}

pub(crate) fn stopped(session_id: SessionId) {
    finalize_status(session_id, CompactionLiveStatus::Stopped, None);
}

pub(crate) fn fail(session_id: SessionId, error: String) {
    finalize_status(session_id, CompactionLiveStatus::Failed, Some(error));
}

fn finalize_status(session_id: SessionId, status: CompactionLiveStatus, error: Option<String>) {
    let now_ms = Utc::now().timestamp_millis();
    if let Ok(mut map) = LIVE_COMPACTIONS.write() {
        if let Some(entry) = map.get_mut(&session_id) {
            entry.snapshot.active = false;
            entry.snapshot.status = status;
            entry.snapshot.queued = false;
            entry.snapshot.retry = None;
            entry.snapshot.error = error;
            entry.finished_at_ms = Some(now_ms);
            entry.bump_seq();
        }
        prune(&mut map, now_ms);
    }
}

pub(crate) fn snapshot(session_id: &SessionId) -> Option<CompactionLiveSnapshot> {
    let now_ms = Utc::now().timestamp_millis();
    let mut map = LIVE_COMPACTIONS.write().ok()?;
    prune(&mut map, now_ms);
    map.get(session_id).map(|entry| entry.to_snapshot(now_ms))
}

#[cfg(test)]
#[path = "compaction_live_tests.rs"]
mod tests;
