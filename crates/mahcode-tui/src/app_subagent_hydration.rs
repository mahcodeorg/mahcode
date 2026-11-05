//! Safe reconciliation of persisted child-session detail into live TUI state.

use mahcode_core::{SessionId, TokenUsage};
use std::time::{Duration, Instant};

use crate::{App, TranscriptItem};

/// Live view-only state for a spawned child subagent session.
#[derive(Clone, Debug)]
pub struct SubagentViewState {
    pub transcript: crate::widgets::TranscriptState,
    pub(crate) pending_assistant: Option<super::PendingAssistant>,
    pub token_usage: TokenUsage,
    /// Input tokens in the child's latest provider request, when reported.
    pub current_prompt_input_tokens: Option<u64>,
    /// Effective child model id (including an explicit child override).
    pub model_id: Option<String>,
    /// Transcript-card timer metadata retained while the parent is elsewhere.
    pub subagent_started_at: Option<Instant>,
    pub subagent_elapsed: Option<Duration>,
    /// Wall-clock ordering for child lifecycle updates from events/catalog.
    pub(crate) status_updated_at: Option<i64>,
    /// Whether persisted child history has been loaded for this view.
    pub history_loaded: bool,
    pub is_running: bool,
}

impl Default for SubagentViewState {
    fn default() -> Self {
        let mut transcript = crate::widgets::TranscriptState::default();
        transcript.set_auto_scroll(true);
        Self {
            transcript,
            pending_assistant: None,
            token_usage: TokenUsage::default(),
            current_prompt_input_tokens: None,
            model_id: None,
            subagent_started_at: None,
            subagent_elapsed: None,
            status_updated_at: None,
            history_loaded: false,
            is_running: false,
        }
    }
}

impl SubagentViewState {
    pub(crate) fn mark_status_updated_now(&mut self) {
        self.status_updated_at = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64,
        );
    }

    /// Stops the live child turn and commits its pending assistant row.
    pub(crate) fn finalize_stream(&mut self) {
        self.is_running = false;
        self.history_loaded = false;
        if let Some(pending) = self.pending_assistant.take() {
            let item = TranscriptItem::Assistant {
                content: pending.content,
                thinking: pending.thinking.map(|thinking| thinking.finish()),
                tools: pending.tools.into_iter().map(|tool| tool.card).collect(),
                duration: Some(pending.started_at.elapsed()),
            };
            self.transcript.replace_at(pending.transcript_index, item);
        }
    }
}

impl App {
    /// Applies a persisted child transcript if doing so cannot replace a live
    /// streamed assistant turn. Returns `false` when the response arrived
    /// during live streaming and should be fetched again after completion.
    pub fn hydrate_subagent_view(
        &mut self,
        child_id: SessionId,
        items: Vec<TranscriptItem>,
        usage: TokenUsage,
        current_prompt_input_tokens: Option<u64>,
        model_id: Option<String>,
    ) -> bool {
        // Session metadata is authoritative for the child even during a live
        // turn (especially when the child selected a different model).
        self.subagent_views.entry(child_id).or_default().model_id = model_id.clone();
        if let Some(model_id) = model_id {
            let mut pending_changed = false;
            if let Some(pending) = &mut self.pending_assistant {
                for tool in &mut pending.tools {
                    if tool.card.subagent_session_id == Some(child_id) {
                        tool.card.subagent_model_id = Some(model_id.clone());
                        pending_changed = true;
                    }
                }
            }
            if pending_changed {
                self.refresh_pending();
            }
            for (index, item) in self.transcript.items().iter().enumerate() {
                let TranscriptItem::Assistant { tools, .. } = item else {
                    continue;
                };
                if !tools
                    .iter()
                    .any(|tool| tool.subagent_session_id == Some(child_id))
                {
                    continue;
                }
                let mut item = item.clone();
                if let TranscriptItem::Assistant { tools, .. } = &mut item {
                    for tool in tools {
                        if tool.subagent_session_id == Some(child_id) {
                            tool.subagent_model_id = Some(model_id.clone());
                        }
                    }
                }
                self.transcript.replace_at(index, item);
                break;
            }
        }
        let view = self.subagent_views.entry(child_id).or_default();
        if view.is_running || view.pending_assistant.is_some() {
            return false;
        }
        if items.is_empty() && !view.transcript.items().is_empty() {
            return false;
        }

        view.token_usage = usage;
        view.current_prompt_input_tokens = current_prompt_input_tokens;
        view.transcript.clear();
        for item in items {
            view.transcript.push(item);
        }
        view.transcript.scroll_to_bottom();
        view.history_loaded = true;
        self.restore_compaction_dividers(child_id);
        true
    }
}

#[cfg(test)]
#[path = "app_subagent_hydration_tests.rs"]
mod tests;
