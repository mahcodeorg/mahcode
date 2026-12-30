//! Bot order: displayed order and queued moves.

use super::*;

impl State {
    /// The bot order currently displayed: saved order with any queued moves replayed.
    pub fn displayed_bot_order(&self) -> Vec<String> {
        if self.pending_moves.is_empty() {
            self.bot_order.clone()
        } else {
            replay_moves(&self.bot_order, &self.pending_moves)
        }
    }

    /// Shows a reorder move at once and queues it to be saved one batch at a time.
    pub fn move_bot(&mut self, mv: OrderMove, known: Vec<String>) {
        self.pending_moves.push(PendingMove { mv, known });
        self.sort_bots();
        self.flush_bot_order();
    }

    pub(in crate::ui) fn flush_bot_order(&mut self) {
        if self.saving_order || self.pending_moves.is_empty() {
            return;
        }
        self.saving_order = true;
        let batch = self.pending_moves.clone();
        self.ask(Request::SaveBotOrder {
            base_revision: self.ui_state_revision,
            base_order: self.bot_order.clone(),
            batch,
        });
    }
}
