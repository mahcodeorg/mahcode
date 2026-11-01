//! Restores child session summaries into the parent transcript and drawer.

use mahcode_core::SessionId;

use crate::{App, TranscriptItem, widgets::ToolCardState};

impl App {
    /// Restores a child summary from the durable catalog, preserving its
    /// discoverable transcript card across session navigation.
    pub fn restore_child_summary(
        &mut self,
        child_session_id: SessionId,
        agent: String,
        status: String,
        task: Option<String>,
    ) {
        let status = self
            .subagents
            .iter()
            .find(|child| child.session_id == child_session_id)
            .filter(|child| {
                matches!(child.status.as_str(), "completed" | "failed" | "faulted")
                    && status == "running"
            })
            .map(|child| child.status.clone())
            .unwrap_or(status);
        if let Some(existing) = self
            .subagents
            .iter_mut()
            .find(|child| child.session_id == child_session_id)
        {
            existing.agent.clone_from(&agent);
            existing.status.clone_from(&status);
        } else {
            self.subagents.push(crate::SubagentInfo {
                session_id: child_session_id,
                agent: agent.clone(),
                status: status.clone(),
            });
        }

        let running = status == "running";
        let success = status == "completed";
        let view = self.subagent_views.entry(child_session_id).or_default();
        view.is_running = running;
        if !running {
            view.finalize_stream();
        }
        if view.transcript.items().is_empty()
            && let Some(task) = task.as_deref().filter(|task| !task.trim().is_empty())
        {
            view.transcript.push(TranscriptItem::User(task.to_string()));
        }

        let pending_updated = self.pending_assistant.as_mut().is_some_and(|pending| {
            let mut matches = pending
                .tools
                .iter_mut()
                .filter(|tool| tool.card.subagent_session_id == Some(child_session_id));
            if let Some(tool) = matches.next() {
                apply_restored_status(&mut tool.card, running, success);
                return true;
            }
            let mut candidates = pending.tools.iter_mut().filter(|tool| {
                tool.card.subagent_session_id.is_none()
                    && matches_restored_child(&tool.card, &agent, task.as_deref())
            });
            let Some(tool) = candidates.next() else {
                return false;
            };
            if candidates.next().is_some() {
                return false;
            }
            tool.card.subagent_session_id = Some(child_session_id);
            apply_restored_status(&mut tool.card, running, success);
            true
        });
        if pending_updated {
            self.refresh_pending();
            return;
        }

        if let Some((index, item)) = self
            .transcript
            .items()
            .iter()
            .enumerate()
            .find(|(_, item)| has_child_card(item, child_session_id))
        {
            let mut item = item.clone();
            if let TranscriptItem::Assistant { tools, .. } = &mut item {
                for tool in tools {
                    if tool.subagent_session_id == Some(child_session_id) {
                        apply_restored_status(tool, running, success);
                    }
                }
            }
            self.transcript.replace_at(index, item);
            return;
        }

        let candidates = self
            .transcript
            .items()
            .iter()
            .enumerate()
            .flat_map(|(item_index, item)| {
                let TranscriptItem::Assistant { tools, .. } = item else {
                    return Vec::new();
                };
                tools
                    .iter()
                    .enumerate()
                    .filter(|(_, tool)| {
                        tool.subagent_session_id.is_none()
                            && matches_restored_child(tool, &agent, task.as_deref())
                    })
                    .map(|(tool_index, _)| (item_index, tool_index))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        if let [(item_index, tool_index)] = candidates.as_slice() {
            let mut item = self.transcript.items()[*item_index].clone();
            if let TranscriptItem::Assistant { tools, .. } = &mut item {
                let tool = &mut tools[*tool_index];
                tool.subagent_session_id = Some(child_session_id);
                apply_restored_status(tool, running, success);
            }
            self.transcript.replace_at(*item_index, item);
            return;
        }

        let task = task.unwrap_or_else(|| "Delegated task details unavailable".into());
        let mut card = ToolCardState::subagent(agent, task);
        card.subagent_session_id = Some(child_session_id);
        apply_restored_status(&mut card, running, success);
        self.transcript.push(TranscriptItem::Assistant {
            content: String::new(),
            thinking: None,
            tools: vec![card],
            duration: None,
        });
    }
}

fn has_child_card(item: &TranscriptItem, child_session_id: SessionId) -> bool {
    matches!(item,
        TranscriptItem::Assistant { tools, .. }
            if tools.iter().any(|tool| tool.subagent_session_id == Some(child_session_id)))
}

fn apply_restored_status(card: &mut ToolCardState, running: bool, success: bool) {
    card.completed = !running;
    card.is_error = !running && !success;
}

fn matches_restored_child(card: &ToolCardState, agent: &str, task: Option<&str>) -> bool {
    if !matches!(card.tool_name.as_str(), "subagent" | "spawn_agent") {
        return false;
    }
    let Some(key) = task.filter(|task| !task.trim().is_empty()) else {
        return card.subagent_name() == agent
            || card
                .arguments
                .get("display_name")
                .and_then(serde_json::Value::as_str)
                == Some(agent);
    };
    [
        card.arguments
            .get("display_name")
            .and_then(serde_json::Value::as_str),
        card.arguments
            .get("title")
            .and_then(serde_json::Value::as_str),
        card.subagent_prompt(),
    ]
    .into_iter()
    .flatten()
    .any(|candidate| candidate.trim() == key.trim())
        || (key.trim() == agent.trim() && card.subagent_name() == agent)
}
