use mahcode_core::SessionId;

use crate::TranscriptItem;
use crate::app::App;

impl App {
    /// Merges checkpoint-derived divider locations with lifecycle events
    /// already observed during this process.
    #[doc(hidden)]
    pub fn merge_compaction_dividers(
        &mut self,
        session_id: SessionId,
        durable: Vec<(usize, &'static str)>,
    ) {
        if durable.is_empty() {
            return;
        }
        let dividers = self.compaction_dividers.entry(session_id).or_default();
        let max_durable_index = durable.iter().map(|(idx, _)| *idx).max().unwrap_or(0);
        // Only an unfinished in-flight Started divider that has no Completed marker
        // and appears strictly after the durable set should be retained.
        let in_flight: Vec<(usize, String)> = dividers
            .drain(..)
            .filter(|(idx, text)| {
                *idx > max_durable_index && text.as_str() == "--- Compaction Started ---"
            })
            .collect();
        dividers.extend(durable.into_iter().map(|(idx, text)| (idx, text.to_string())));
        dividers.extend(in_flight);
        dividers.sort_by_key(|(index, _)| *index);
        dividers.dedup();
    }

    /// Appends a transcript-only compaction marker and remembers its position
    /// so durable history hydration can restore it without persisting it as a
    /// provider-visible message.
    #[doc(hidden)]
    pub fn append_compaction_divider(&mut self, session_id: SessionId, text: &str) {
        let transcript = if self.active_session_id == Some(session_id) {
            Some(&mut self.transcript)
        } else {
            self.subagent_views
                .get_mut(&session_id)
                .map(|view| &mut view.transcript)
        };
        let Some(transcript) = transcript else {
            return;
        };

        // Deduplication: don't append if the last item is already this exact divider
        if let Some(TranscriptItem::System(existing)) = transcript.items().last() {
            if existing == text {
                return;
            }
        }

        let item = TranscriptItem::System(text.to_string());
        let index = transcript.push(item);
        let dividers = self.compaction_dividers.entry(session_id).or_default();
        let history_index = index.saturating_sub(dividers.len());
        dividers.push((history_index, text.to_string()));
    }

    /// Appends a synthesized compaction summary assistant card if one was not
    /// already added (e.g. via live streaming).
    #[doc(hidden)]
    pub fn append_compaction_summary(&mut self, session_id: SessionId, summary: &str) {
        let transcript = if self.active_session_id == Some(session_id) {
            Some(&mut self.transcript)
        } else {
            self.subagent_views
                .get_mut(&session_id)
                .map(|view| &mut view.transcript)
        };
        let Some(transcript) = transcript else {
            return;
        };

        if let Some(TranscriptItem::Assistant { content, .. }) = transcript.items().last() {
            if content.trim() == summary.trim() {
                return;
            }
        }

        let item = TranscriptItem::Assistant {
            content: summary.to_string(),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        };
        transcript.push(item);
    }

    /// Reapplies this session's in-memory markers after persisted history
    /// replaces the transcript during reconciliation.
    #[doc(hidden)]
    pub fn restore_compaction_dividers(&mut self, session_id: SessionId) {
        let Some(dividers) = self.compaction_dividers.get(&session_id).cloned() else {
            return;
        };
        let active_session = self.active_session_id == Some(session_id)
            || (self.active_session_id.is_none() && !self.subagent_views.contains_key(&session_id));

        let total_started = dividers
            .iter()
            .filter(|(_, text)| text == "--- Compaction Started ---")
            .count();
        let total_completed = dividers
            .iter()
            .filter(|(_, text)| text == "--- Compaction Completed ---")
            .count();

        if active_session {
            let mut existing_started = self
                .transcript
                .items()
                .iter()
                .filter(|item| {
                    matches!(item, TranscriptItem::System(text) if text == "--- Compaction Started ---")
                })
                .count();
            let mut existing_completed = self
                .transcript
                .items()
                .iter()
                .filter(|item| {
                    matches!(item, TranscriptItem::System(text) if text == "--- Compaction Completed ---")
                })
                .count();

            let mut inserted_count = 0;
            for (index, text) in dividers {
                if text == "--- Compaction Started ---" && existing_started >= total_started {
                    continue;
                }
                if text == "--- Compaction Completed ---" && existing_completed >= total_completed {
                    continue;
                }

                let target_index = index + inserted_count;
                let already_present = self.transcript.items().get(target_index).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ) || self.transcript.items().get(target_index + 1).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ) || (target_index > 0 && self.transcript.items().get(target_index - 1).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ));
                if already_present {
                    continue;
                }

                let is_started = text == "--- Compaction Started ---";
                let inserted_at = self.transcript.insert_at(target_index, TranscriptItem::System(text));
                inserted_count += 1;
                if is_started {
                    existing_started += 1;
                } else {
                    existing_completed += 1;
                }

                if let Some(pending) = self.pending_assistant.as_mut()
                    && pending.transcript_index >= inserted_at
                {
                    pending.transcript_index += 1;
                }
            }
        } else if let Some(view) = self.subagent_views.get_mut(&session_id) {
            let mut existing_started = view
                .transcript
                .items()
                .iter()
                .filter(|item| {
                    matches!(item, TranscriptItem::System(text) if text == "--- Compaction Started ---")
                })
                .count();
            let mut existing_completed = view
                .transcript
                .items()
                .iter()
                .filter(|item| {
                    matches!(item, TranscriptItem::System(text) if text == "--- Compaction Completed ---")
                })
                .count();

            let mut inserted_count = 0;
            for (index, text) in dividers {
                if text == "--- Compaction Started ---" && existing_started >= total_started {
                    continue;
                }
                if text == "--- Compaction Completed ---" && existing_completed >= total_completed {
                    continue;
                }

                let target_index = index + inserted_count;
                let already_present = view.transcript.items().get(target_index).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ) || view.transcript.items().get(target_index + 1).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ) || (target_index > 0 && view.transcript.items().get(target_index - 1).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ));
                if already_present {
                    continue;
                }

                let is_started = text == "--- Compaction Started ---";
                let inserted_at = view.transcript.insert_at(target_index, TranscriptItem::System(text));
                inserted_count += 1;
                if is_started {
                    existing_started += 1;
                } else {
                    existing_completed += 1;
                }

                if let Some(pending) = view.pending_assistant.as_mut()
                    && pending.transcript_index >= inserted_at
                {
                    pending.transcript_index += 1;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "app_compaction_dividers_tests.rs"]
mod tests;
