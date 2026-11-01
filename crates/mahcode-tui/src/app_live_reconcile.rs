//! Preserve the active assistant row while durable history is reloaded.

use mahcode_core::MessageId;

use super::{App, TranscriptItem};

impl App {
    /// Sequence history loads so late older results cannot regress a newer view.
    pub fn next_history_request(&mut self) -> u64 {
        self.history_request_sequence = self.history_request_sequence.wrapping_add(1);
        self.history_request_sequence
    }

    pub fn is_latest_history_request(&self, sequence: u64) -> bool {
        self.history_request_sequence == sequence
    }

    /// Distinguish local input from an in-flight durable history snapshot.
    pub fn history_input_generation(&self) -> u64 {
        self.history_input_generation
    }

    pub(crate) fn advance_history_input_generation(&mut self) {
        self.history_input_generation = self.history_input_generation.wrapping_add(1);
    }

    /// Record a daemon-reported status without mistaking it for an unsaved
    /// locally submitted turn when deciding whether to reload history.
    pub fn restore_parent_running_status(&mut self, running: bool) {
        if running && !self.is_running {
            self.remote_only_running = true;
        } else if !running {
            self.remote_only_running = false;
        }
        self.is_running = running;
    }

    /// Marks a turn submitted by this client, whose local transcript must survive
    /// stale history snapshots until the turn has finished.
    pub fn mark_local_parent_turn(&mut self) {
        self.remote_only_running = false;
        self.advance_history_input_generation();
    }

    /// Whether this client owns unsaved parent-turn state.
    pub fn has_local_parent_turn(&self) -> bool {
        self.is_running && !self.remote_only_running
    }
    /// Durable ID of the most recently submitted local prompt.
    pub fn local_turn_message_id(&self) -> Option<MessageId> {
        self.local_turn_message_id
    }

    /// The message currently receiving stream deltas, if any.
    pub fn pending_message_id(&self) -> Option<MessageId> {
        self.pending_assistant
            .as_ref()
            .map(|pending| pending.message_id)
    }

    /// Reinsert the live row after history cleared the transcript and update
    /// its index so subsequent deltas continue updating the correct row.
    pub fn rebase_pending_after_history(&mut self) {
        let Some(pending) = self.pending_assistant.as_mut() else {
            return;
        };
        let row = TranscriptItem::Assistant {
            content: pending.content.clone(),
            thinking: pending.thinking.clone(),
            tools: pending.tools.iter().map(|tool| tool.card.clone()).collect(),
            duration: None,
        };
        pending.transcript_index = self.transcript.push(row);
    }
}

#[cfg(test)]
#[path = "app_live_reconcile_tests.rs"]
mod tests;
