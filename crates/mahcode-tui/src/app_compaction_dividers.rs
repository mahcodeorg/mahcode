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
        let dividers = self.compaction_dividers.entry(session_id).or_default();
        let mut seen = std::collections::HashMap::<(usize, &'static str), usize>::new();
        for (index, text) in durable {
            let occurrence = seen.entry((index, text)).or_default();
            *occurrence += 1;
            let represented = dividers
                .iter()
                .filter(|(known_index, known_text)| *known_index == index && known_text == text)
                .count();
            if *occurrence > represented {
                dividers.push((index, text.to_string()));
            }
        }
        dividers.sort_by_key(|(index, _)| *index);
    }

    /// Appends a transcript-only compaction marker and remembers its position
    /// so durable history hydration can restore it without persisting it as a
    /// provider-visible message.
    #[doc(hidden)]
    pub fn append_compaction_divider(&mut self, session_id: SessionId, text: &str) {
        let item = TranscriptItem::System(text.to_string());
        let index = if self.active_session_id == Some(session_id) {
            Some(self.transcript.push(item.clone()))
        } else {
            self.subagent_views
                .get_mut(&session_id)
                .map(|view| view.transcript.push(item.clone()))
        };
        if let Some(index) = index {
            let dividers = self.compaction_dividers.entry(session_id).or_default();
            let history_index = index.saturating_sub(dividers.len());
            dividers.push((history_index, text.to_string()));
        }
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
        for (offset, (index, text)) in dividers.into_iter().enumerate() {
            if active_session {
                let target_index = index + offset;
                if self.transcript.items().get(target_index).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ) {
                    continue;
                }
                let inserted_at = self
                    .transcript
                    .insert_at(target_index, TranscriptItem::System(text));
                if let Some(pending) = self.pending_assistant.as_mut()
                    && pending.transcript_index >= inserted_at
                {
                    pending.transcript_index += 1;
                }
            } else if let Some(view) = self.subagent_views.get_mut(&session_id) {
                let target_index = index + offset;
                if view.transcript.items().get(target_index).is_some_and(
                    |item| matches!(item, TranscriptItem::System(existing) if existing == &text),
                ) {
                    continue;
                }
                let inserted_at = view
                    .transcript
                    .insert_at(target_index, TranscriptItem::System(text));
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
