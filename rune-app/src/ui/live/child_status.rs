//! Status broadcasts for children linked to a loaded parent transcript.

use super::{After, State};
use crate::model::subagent::{ChildLink, ChildStatus};
use crate::ui::Chat;

pub(in crate::ui) fn update(chat: &mut Chat, id: &str, status: &str, now_ms: i64) -> bool {
    if !chat.subagents.contains_key(id)
        && !chat
            .resolved_subagents
            .values()
            .any(|call| call.session_id.as_deref() == Some(id))
    {
        return false;
    }
    let status = match status {
        "running" => ChildStatus::Running,
        "faulted" => ChildStatus::Failed,
        "idle" | "completed" => ChildStatus::Completed,
        _ => return false,
    };
    let entry = chat
        .subagents
        .entry(id.to_owned())
        .or_insert_with(|| ChildLink {
            session_id: id.to_owned(),
            agent: None,
            model: None,
            status: ChildStatus::Unknown,
            summary: None,
            started_at_ms: None,
            ended_at_ms: None,
        });
    if entry.status == status
        || (status != ChildStatus::Running
            && !matches!(entry.status, ChildStatus::Running | ChildStatus::Unknown))
    {
        return false;
    }
    entry.status = status;
    if status == ChildStatus::Running {
        entry.started_at_ms.get_or_insert(now_ms);
        entry.ended_at_ms = None;
    } else {
        entry.ended_at_ms.get_or_insert(now_ms);
    }
    chat.subagents_dirty = true;
    true
}

impl State {
    pub(super) fn apply_child_status(
        &mut self,
        session_id: &str,
        status: &str,
        now_ms: i64,
        after: &mut After,
    ) {
        for (parent, chat) in &mut self.chats {
            if parent != session_id && update(chat, session_id, status, now_ms) {
                after.rebuild.insert(parent.clone());
            }
        }
    }
}
