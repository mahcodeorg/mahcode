//! Live compaction state, progress tracking, UTF-8 size capping, and snapshot/event merging.
//!
//! Mirrors `frontend/src/session/summaryProgress.ts` and
//! `frontend/src/components/session/overview/compactionLiveState.ts`.

use serde::Deserialize;

use super::wire::Event;

pub const MAX_THINKING_BYTES: usize = 64 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 128 * 1024;

/// Retry metadata for a failed utility model call.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ModelRetry {
    pub attempt: u32,
    pub max_retries: u32,
    pub retry_in_seconds: u64,
    pub error: String,
}

/// Snapshot of a running summary (compaction, handoff, or engine migration).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SummaryProgressSnapshot {
    pub compaction_ms: Option<i64>,
    pub handoff_ms: Option<i64>,
    pub migration_ms: Option<i64>,
    pub words: u64,
    pub writing: bool,
    pub thinking: bool,
    pub queued: bool,
    pub retry: Option<ModelRetry>,
}

/// What `GET /api/sessions/{id}` says about a summary for a model switch.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MigrationRecord {
    pub migration: Option<ActiveMigration>,
    pub summary_progress: Option<SummaryProgressSnapshot>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActiveMigration {
    pub headline: String,
}

/// Stage derived from [`SummaryProgress`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SummaryProgressStage {
    Waiting,
    #[default]
    Reading,
    Thinking,
    Writing,
    Finishing,
}

/// Progress tracked per session from WS events or snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummaryProgress {
    pub words: u64,
    pub writing: bool,
    pub thinking: bool,
    pub retry: Option<ModelRetry>,
    pub queued: bool,
    pub mid_word: bool,
}

impl SummaryProgress {
    pub fn stage(&self) -> SummaryProgressStage {
        if self.queued {
            SummaryProgressStage::Waiting
        } else if self.writing {
            SummaryProgressStage::Writing
        } else if self.thinking {
            SummaryProgressStage::Thinking
        } else {
            SummaryProgressStage::Reading
        }
    }

    pub fn from_snapshot(s: &SummaryProgressSnapshot) -> SummaryProgress {
        SummaryProgress {
            words: s.words,
            writing: s.writing,
            thinking: s.thinking,
            queued: s.queued,
            retry: s.retry.clone(),
            mid_word: false,
        }
    }

    /// Merges a refreshed snapshot without regressing words or stage.
    pub fn merge_snapshot(&mut self, s: &SummaryProgressSnapshot) {
        self.words = self.words.max(s.words);
        self.thinking |= s.thinking;
        self.writing |= s.writing;
        if s.queued && !self.thinking && !self.writing {
            self.queued = true;
        } else if self.thinking || self.writing {
            self.queued = false;
        }
        if let Some(retry) = &s.retry {
            self.retry = Some(retry.clone());
        }
    }

    /// Apply one chunk of output, clearing any retry or queue wait notice.
    pub fn add_output(&mut self, delta: &str, thinking: bool, words: Option<u64>) {
        self.retry = None;
        self.queued = false;
        if thinking {
            self.thinking = true;
            if let Some(w) = words {
                self.words = w;
            }
            return;
        }
        self.writing = true;
        if let Some(w) = words {
            self.words = w;
            self.mid_word = false;
            return;
        }
        let chunks = delta.split_whitespace().count() as u64;
        let starts_non_ws = delta.chars().next().is_some_and(|c| !c.is_whitespace());
        let joined = if self.mid_word && starts_non_ws { 1 } else { 0 };
        self.words = self.words.saturating_add(chunks).saturating_sub(joined);
        self.mid_word = delta.chars().last().is_some_and(|c| !c.is_whitespace());
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompactionLiveStatus {
    #[default]
    Running,
    Completed,
    Failed,
    Stopped,
}

impl CompactionLiveStatus {
    pub fn badge(self) -> &'static str {
        match self {
            CompactionLiveStatus::Running => "Live",
            CompactionLiveStatus::Completed => "Completed",
            CompactionLiveStatus::Failed => "Failed",
            CompactionLiveStatus::Stopped => "Stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompactionLiveStage {
    Waiting,
    #[default]
    Reading,
    Thinking,
    Writing,
}

impl CompactionLiveStage {
    pub fn badge(self) -> &'static str {
        match self {
            CompactionLiveStage::Waiting => "Queued",
            CompactionLiveStage::Reading => "Reading",
            CompactionLiveStage::Thinking => "Thinking",
            CompactionLiveStage::Writing => "Writing",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CompactionInputItem {
    pub role: String,
    pub chars: u64,
    pub preview: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CompactionLiveInput {
    pub total_messages: u64,
    pub older_message_count: u64,
    pub kept_tail_count: u64,
    pub kept_turns: u64,
    pub tokens_before: u64,
    pub context_tokens_before: Option<u64>,
    pub has_previous_checkpoint: bool,
    pub previous_checkpoint_chars: u64,
    pub previous_checkpoint_preview: Option<String>,
    pub input_chars: u64,
    pub older_messages: Vec<CompactionInputItem>,
    pub omitted_messages: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CompactionLiveSnapshot {
    pub seq: Option<u64>,
    pub active: bool,
    pub status: CompactionLiveStatus,
    pub model: Option<String>,
    pub started_at_ms: i64,
    pub elapsed_ms: i64,
    pub stage: CompactionLiveStage,
    pub queued: bool,
    pub retry: Option<ModelRetry>,
    pub attempt: u32,
    pub quality_retry_reason: Option<String>,
    pub input: Option<CompactionLiveInput>,
    pub thinking_text: String,
    pub thinking_chars: u64,
    pub thinking_truncated: bool,
    pub output_text: String,
    pub output_chars: u64,
    pub output_truncated: bool,
    pub words: u64,
    /// Tracks whether the previous output delta ended mid-word so word counts stay O(delta).
    #[serde(skip)]
    pub output_mid_word: bool,
    pub tokens_after: Option<u64>,
    pub compacted_message_count: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CompactionLiveResponse {
    pub live: Option<CompactionLiveSnapshot>,
}

pub fn count_words(text: &str) -> u64 {
    text.split_whitespace().count() as u64
}

/// Incremental word counting matching [`count_words`] across chunk boundaries.
pub fn count_words_delta(prev_words: u64, mid_word: bool, delta: &str) -> (u64, bool) {
    if delta.is_empty() {
        return (prev_words, mid_word);
    }
    let chunks = delta.split_whitespace().count() as u64;
    let starts_non_ws = delta.chars().next().is_some_and(|c| !c.is_whitespace());
    let joined = u64::from(mid_word && starts_non_ws);
    let next_words = prev_words.saturating_add(chunks).saturating_sub(joined);
    let next_mid = delta.chars().last().is_some_and(|c| !c.is_whitespace());
    (next_words, next_mid)
}

pub fn approx_k_chars(chars: u64) -> String {
    if chars < 1000 {
        format!("{} chars", format_commas_plain(chars))
    } else {
        let k = (chars as f64 / 1000.0).round() as u64;
        format!("~{}k chars", format_commas_plain(k))
    }
}

fn format_commas_plain(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Append `delta` to `current` without splitting a UTF-8 codepoint or exceeding `max_bytes`.
pub fn append_capped_utf8(
    current: &str,
    delta: &str,
    already_truncated: bool,
    max_bytes: usize,
) -> (String, bool) {
    if already_truncated {
        return (current.to_owned(), true);
    }
    let remaining = max_bytes.saturating_sub(current.len());
    if delta.len() <= remaining {
        let mut out = String::with_capacity(current.len() + delta.len());
        out.push_str(current);
        out.push_str(delta);
        return (out, false);
    }
    let mut out = String::with_capacity(current.len() + remaining);
    out.push_str(current);
    let mut used = 0;
    for ch in delta.chars() {
        let len = ch.len_utf8();
        if used + len > remaining {
            break;
        }
        out.push(ch);
        used += len;
    }
    (out, true)
}

/// True if `event` belongs to the live compaction state machine for `session_id`.
pub fn is_compaction_event(event: &Event, session_id: &str) -> bool {
    match event {
        Event::SessionSummaryProgress {
            session_id: sid, ..
        }
        | Event::UtilityQueued {
            session_id: sid, ..
        }
        | Event::UtilityRetry {
            session_id: sid, ..
        }
        | Event::CompactionCompleted {
            session_id: sid, ..
        }
        | Event::SessionStatusChanged {
            session_id: sid, ..
        } => sid == session_id,
        Event::ErrorOccurred {
            session_id: Some(sid),
            ..
        } => sid == session_id,
        _ => false,
    }
}

/// Merge a freshly fetched snapshot into the currently displayed state without regressing
/// terminal states or newer WS deltas from the same attempt.
pub fn merge_live_snapshot(
    prev: Option<CompactionLiveSnapshot>,
    incoming: Option<CompactionLiveSnapshot>,
) -> Option<CompactionLiveSnapshot> {
    let incoming = match incoming {
        Some(inc) => inc,
        None => return prev,
    };
    let prev = match prev {
        Some(p) => p,
        None => return Some(incoming),
    };
    if incoming.started_at_ms > prev.started_at_ms {
        return Some(incoming);
    }
    if incoming.started_at_ms < prev.started_at_ms {
        return Some(prev);
    }
    if !prev.active && incoming.active {
        return Some(prev);
    }
    if !incoming.active {
        return Some(incoming);
    }
    if incoming.attempt > prev.attempt {
        return Some(incoming);
    }
    if incoming.attempt < prev.attempt {
        return Some(prev);
    }

    let keep_prev_thinking = prev.thinking_chars > incoming.thinking_chars;
    let keep_prev_output = prev.output_chars > incoming.output_chars;
    let thinking_text = if keep_prev_thinking {
        prev.thinking_text
    } else {
        incoming.thinking_text
    };
    let thinking_chars = if keep_prev_thinking {
        prev.thinking_chars
    } else {
        incoming.thinking_chars
    };
    let thinking_truncated = if keep_prev_thinking {
        prev.thinking_truncated
    } else {
        incoming.thinking_truncated
    };
    let output_text = if keep_prev_output {
        prev.output_text
    } else {
        incoming.output_text
    };
    let output_chars = if keep_prev_output {
        prev.output_chars
    } else {
        incoming.output_chars
    };
    let output_truncated = if keep_prev_output {
        prev.output_truncated
    } else {
        incoming.output_truncated
    };
    let words = if keep_prev_output {
        prev.words
    } else {
        incoming.words
    };
    let output_mid_word = if keep_prev_output {
        prev.output_mid_word
    } else {
        output_text
            .chars()
            .last()
            .is_some_and(|c| !c.is_whitespace())
    };
    let stage = if incoming.queued {
        CompactionLiveStage::Waiting
    } else if output_chars > 0 {
        CompactionLiveStage::Writing
    } else if thinking_chars > 0 {
        CompactionLiveStage::Thinking
    } else {
        CompactionLiveStage::Reading
    };

    Some(CompactionLiveSnapshot {
        thinking_text,
        thinking_chars,
        thinking_truncated,
        output_text,
        output_chars,
        output_truncated,
        words,
        output_mid_word,
        stage,
        ..incoming
    })
}

/// Apply one live WS event to the current compaction snapshot for `session_id`.
pub fn apply_compaction_event(
    current: Option<CompactionLiveSnapshot>,
    event: &Event,
    session_id: &str,
) -> Option<CompactionLiveSnapshot> {
    let mut snap = current?;
    if !is_compaction_event(event, session_id) {
        return Some(snap);
    }
    match event {
        Event::SessionSummaryProgress {
            delta,
            thinking,
            words,
            ..
        } => {
            if !snap.active {
                return Some(snap);
            }
            snap.queued = false;
            snap.retry = None;
            if *thinking {
                let (text, truncated) = append_capped_utf8(
                    &snap.thinking_text,
                    delta,
                    snap.thinking_truncated,
                    MAX_THINKING_BYTES,
                );
                snap.thinking_text = text;
                snap.thinking_chars = snap
                    .thinking_chars
                    .saturating_add(delta.chars().count() as u64);
                snap.thinking_truncated = truncated;
                if let Some(w) = words {
                    snap.words = *w;
                }
                if snap.stage != CompactionLiveStage::Writing {
                    snap.stage = CompactionLiveStage::Thinking;
                }
            } else {
                let (text, truncated) = append_capped_utf8(
                    &snap.output_text,
                    delta,
                    snap.output_truncated,
                    MAX_OUTPUT_BYTES,
                );
                snap.output_chars = snap
                    .output_chars
                    .saturating_add(delta.chars().count() as u64);
                let (next_words, next_mid) =
                    count_words_delta(snap.words, snap.output_mid_word, delta);
                snap.words = match words {
                    Some(w) => *w,
                    None => next_words,
                };
                snap.output_mid_word = next_mid;
                snap.output_text = text;
                snap.output_truncated = truncated;
                snap.stage = CompactionLiveStage::Writing;
            }
        }
        Event::UtilityQueued { waiting, .. } if snap.active => {
            snap.queued = *waiting;
            snap.stage = if *waiting {
                CompactionLiveStage::Waiting
            } else if snap.output_chars > 0 {
                CompactionLiveStage::Writing
            } else if snap.thinking_chars > 0 {
                CompactionLiveStage::Thinking
            } else {
                CompactionLiveStage::Reading
            };
        }
        Event::UtilityRetry {
            discard_preview,
            attempt,
            max_retries,
            retry_in_seconds,
            error,
            ..
        } if snap.active => {
            if *discard_preview {
                snap.thinking_text.clear();
                snap.thinking_chars = 0;
                snap.thinking_truncated = false;
                snap.output_text.clear();
                snap.output_chars = 0;
                snap.output_truncated = false;
                snap.words = 0;
                snap.output_mid_word = false;
                snap.stage = CompactionLiveStage::Reading;
            }
            snap.queued = false;
            snap.retry = Some(ModelRetry {
                attempt: *attempt,
                max_retries: *max_retries,
                retry_in_seconds: *retry_in_seconds,
                error: error.clone(),
            });
        }
        Event::CompactionCompleted {
            summary,
            tokens_after,
            compacted_message_count,
            ..
        } => {
            let final_summary = summary.as_deref().unwrap_or(&snap.output_text).to_owned();
            let (capped, truncated) =
                append_capped_utf8("", &final_summary, false, MAX_OUTPUT_BYTES);
            snap.active = false;
            snap.status = CompactionLiveStatus::Completed;
            snap.queued = false;
            snap.retry = None;
            if tokens_after.is_some() {
                snap.tokens_after = *tokens_after;
            }
            if compacted_message_count.is_some() {
                snap.compacted_message_count = *compacted_message_count;
            }
            snap.output_text = capped;
            snap.output_chars = final_summary.chars().count() as u64;
            snap.output_truncated = truncated;
            snap.words = count_words(&final_summary);
            snap.output_mid_word = final_summary
                .chars()
                .last()
                .is_some_and(|c| !c.is_whitespace());
        }
        Event::ErrorOccurred { message, .. } if snap.active => {
            snap.active = false;
            snap.status = CompactionLiveStatus::Failed;
            snap.queued = false;
            snap.retry = None;
            snap.error = Some(message.clone());
        }
        Event::SessionStatusChanged { status, .. } if status != "running" && snap.active => {
            snap.active = false;
            snap.status = CompactionLiveStatus::Stopped;
            snap.queued = false;
            snap.retry = None;
        }
        _ => {}
    }
    Some(snap)
}
