//! Apply durable child completion reports without rebuilding live transcript state.

use mahcode_core::SessionId;

use super::app_child_restore::{insert_child_card_near_spawn, update_unlinked_spawn_card};
use crate::widgets::ToolCardState;
use crate::{App, SubagentInfo, TranscriptItem};

impl App {
    /// Reconcile one durable background completion while preserving any live
    /// assistant stream and its transcript index.
    pub fn reconcile_subagent_report(
        &mut self,
        child_id: SessionId,
        agent: String,
        summary: String,
        success: bool,
    ) {
        let status = if success { "completed" } else { "failed" };
        if let Some(subagent) = self
            .subagents
            .iter_mut()
            .find(|subagent| subagent.session_id == child_id)
        {
            subagent.status = status.to_string();
        } else {
            self.subagents.push(SubagentInfo {
                session_id: child_id,
                agent: agent.clone(),
                status: status.to_string(),
            });
        }
        let view = self.subagent_views.entry(child_id).or_default();
        view.mark_status_updated_now();
        view.finalize_stream();

        let mut card_found = false;
        for index in 0..self.transcript.items().len() {
            let mut item = self.transcript.items()[index].clone();
            let TranscriptItem::Assistant { tools, .. } = &mut item else {
                continue;
            };
            let mut changed = false;
            for card in tools {
                if card.subagent_session_id == Some(child_id) {
                    settle_card(card, success, &summary);
                    changed = true;
                    card_found = true;
                }
            }
            if changed {
                self.transcript.replace_at(index, item);
            }
        }

        let pending_changed = self.pending_assistant.as_mut().is_some_and(|pending| {
            let mut changed = false;
            for tool in &mut pending.tools {
                if tool.card.subagent_session_id == Some(child_id) {
                    settle_card(&mut tool.card, success, &summary);
                    changed = true;
                    card_found = true;
                }
            }
            changed
        });
        if pending_changed {
            self.refresh_pending();
        }

        if !card_found {
            card_found = update_unlinked_spawn_card(self, child_id, &agent, false, |card| {
                settle_card(card, success, &summary);
            });
        }

        if !card_found {
            insert_child_card_near_spawn(
                self,
                ToolCardState {
                    tool_name: "subagent".into(),
                    arguments: serde_json::json!({
                        "agent": agent,
                        "task": summary.clone(),
                        "mode": "background",
                    }),
                    output: Some(summary),
                    images: Vec::new(),
                    is_error: !success,
                    completed: true,
                    interrupted: false,
                    is_expanded: false,
                    subagent_session_id: Some(child_id),
                    subagent_model_id: None,
                    subagent_started_at: None,
                    subagent_elapsed: None,
                },
                None,
            );
        }
    }
}

fn settle_card(card: &mut ToolCardState, success: bool, summary: &str) {
    if card.subagent_status_unknown() {
        card.output = Some(summary.to_owned());
    }
    card.completed = true;
    card.is_error = !success;
    card.finish_subagent_timer();
}

#[cfg(test)]
#[path = "app_subagent_reconcile_tests.rs"]
mod tests;
