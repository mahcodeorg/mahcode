//! Restores child session summaries into the parent transcript and drawer.

use mahcode_core::SessionId;
use std::time::{Duration, Instant};

use crate::{App, TranscriptItem, widgets::ToolCardState};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChildSummaryMetadata {
    pub model_id: Option<String>,
    pub elapsed: Option<Duration>,
    /// Durable lifecycle timestamp as Unix epoch milliseconds.
    pub status_updated_at: Option<i64>,
}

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
        self.restore_child_summary_with_metadata(child_session_id, agent, status, task, None, None);
    }

    /// Restores a child summary while carrying durable presentation metadata
    /// from the session catalog. Existing live in-memory values remain primary.
    pub fn restore_child_summary_with_metadata(
        &mut self,
        child_session_id: SessionId,
        agent: String,
        status: String,
        task: Option<String>,
        model_id: Option<String>,
        elapsed: Option<Duration>,
    ) {
        self.restore_child_summary_with_status_timestamp(
            child_session_id,
            agent,
            status,
            task,
            ChildSummaryMetadata {
                model_id,
                elapsed,
                status_updated_at: None,
            },
        );
    }

    /// Restores a child summary with the durable lifecycle timestamp used to
    /// order it against local events received while another session was active.
    /// The metadata includes the durable lifecycle timestamp, when available.
    pub fn restore_child_summary_with_status_timestamp(
        &mut self,
        child_session_id: SessionId,
        agent: String,
        status: String,
        task: Option<String>,
        metadata: ChildSummaryMetadata,
    ) {
        self.restore_child_summary_at_transcript_index(
            child_session_id,
            agent,
            status,
            task,
            metadata,
            None,
        );
    }

    /// Restores a child summary and places a synthetic card at its historical
    /// transcript index when no persisted spawn row can be associated with it.
    /// Returns whether a synthetic row was inserted.
    pub fn restore_child_summary_at_transcript_index(
        &mut self,
        child_session_id: SessionId,
        agent: String,
        status: String,
        task: Option<String>,
        metadata: ChildSummaryMetadata,
        transcript_index: Option<usize>,
    ) -> bool {
        let ChildSummaryMetadata {
            model_id,
            elapsed,
            status_updated_at,
        } = metadata;
        let existing_status = self
            .subagents
            .iter()
            .find(|child| child.session_id == child_session_id)
            .map(|child| child.status.clone());
        let cached_timestamp = self
            .subagent_views
            .get(&child_session_id)
            .and_then(|view| view.status_updated_at);
        let stale_snapshot = status_updated_at
            .zip(cached_timestamp)
            .is_some_and(|(incoming, cached)| incoming <= cached);
        let catalog_is_newer = status_updated_at
            .is_some_and(|incoming| cached_timestamp.is_none_or(|cached| incoming > cached));
        let cached_is_terminal = existing_status
            .as_deref()
            .is_some_and(|existing| matches!(existing, "completed" | "failed" | "faulted"));
        let preserve_cached_status = existing_status.is_some()
            && (stale_snapshot
                || (cached_is_terminal && status_updated_at.is_none() && status == "running"));
        let status = if preserve_cached_status {
            existing_status.clone().unwrap_or(status)
        } else {
            status
        };
        let resumed = status == "running" && cached_is_terminal && catalog_is_newer;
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
        if catalog_is_newer {
            view.status_updated_at = status_updated_at;
        }
        if view.model_id.is_none() {
            view.model_id.clone_from(&model_id);
        }
        if resumed {
            view.subagent_started_at = Some(
                elapsed
                    .and_then(|duration| Instant::now().checked_sub(duration))
                    .unwrap_or_else(Instant::now),
            );
            view.subagent_elapsed = None;
            view.history_loaded = false;
        } else if running && view.subagent_started_at.is_none() && view.subagent_elapsed.is_none() {
            view.subagent_started_at =
                elapsed.and_then(|duration| Instant::now().checked_sub(duration));
        } else if !running && view.subagent_elapsed.is_none() {
            view.subagent_elapsed =
                elapsed.or_else(|| view.subagent_started_at.map(|started| started.elapsed()));
            view.subagent_started_at = None;
        }
        view.is_running = running;
        if !running {
            view.finalize_stream();
        }
        if view.transcript.items().is_empty()
            && let Some(task) = task.as_deref().filter(|task| !task.trim().is_empty())
        {
            view.transcript.push(TranscriptItem::User(task.to_string()));
        }

        if resumed {
            reset_resumed_card_timers(self, child_session_id, elapsed);
        }

        if update_existing_child_card(
            self,
            child_session_id,
            running,
            success,
            model_id.as_deref(),
            elapsed,
        ) {
            return false;
        }

        if update_exact_spawn_card(self, child_session_id, &agent, task.as_deref(), |tool| {
            apply_restored_metadata(tool, running, success, model_id.as_deref(), elapsed);
        }) {
            return false;
        }

        let task = task.unwrap_or_else(|| "Delegated task details unavailable".into());
        let mut card = ToolCardState::subagent(agent, task);
        card.subagent_session_id = Some(child_session_id);
        apply_restored_metadata(&mut card, running, success, model_id.as_deref(), elapsed);
        insert_child_card_near_spawn(self, card, transcript_index);
        true
    }
}

fn reset_resumed_card_timers(
    app: &mut App,
    child_session_id: SessionId,
    elapsed: Option<Duration>,
) {
    let started_at = elapsed
        .and_then(|duration| Instant::now().checked_sub(duration))
        .unwrap_or_else(Instant::now);
    let reset = |card: &mut ToolCardState| {
        if card.subagent_session_id == Some(child_session_id) {
            card.completed = false;
            card.is_error = false;
            card.subagent_started_at = Some(started_at);
            card.subagent_elapsed = None;
        }
    };
    for index in 0..app.transcript.items().len() {
        let mut item = app.transcript.items()[index].clone();
        if let TranscriptItem::Assistant { tools, .. } = &mut item {
            tools.iter_mut().for_each(reset);
            app.transcript.replace_at(index, item);
        }
    }
    if let Some(pending) = &mut app.pending_assistant {
        pending
            .tools
            .iter_mut()
            .for_each(|tool| reset(&mut tool.card));
        app.refresh_pending();
    }
}

/// Associates an unlinked spawn call with a catalog/report child when durable
/// tool output omitted its child ID. Transcript order provides a stable FIFO
/// fallback when exact prompt matching was unavailable.
pub(super) fn update_unlinked_spawn_card(
    app: &mut App,
    child_session_id: SessionId,
    agent: &str,
    allow_fifo_match: bool,
    update: impl FnOnce(&mut ToolCardState),
) -> bool {
    let transcript_locations = app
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
                .filter(|(_, tool)| is_unlinked_spawn_for(tool, agent))
                .map(|(tool_index, _)| (item_index, tool_index))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let transcript_location = transcript_locations.first().copied();
    let pending_location = app.pending_assistant.as_ref().and_then(|pending| {
        pending
            .tools
            .iter()
            .position(|tool| is_unlinked_spawn_for(&tool.card, agent))
            .map(|tool_index| (pending.transcript_index, tool_index))
    });
    let mut distinct_matches = transcript_locations.clone();
    if let Some(pending_location) = pending_location
        && !distinct_matches.contains(&pending_location)
    {
        distinct_matches.push(pending_location);
    }
    if !allow_fifo_match && distinct_matches.len() != 1 {
        return false;
    }

    // The pending assistant duplicates its transcript row and is the source
    // of truth for that row. For distinct rows, preserve the earlier spawn.
    let update_pending = match (transcript_location, pending_location) {
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(transcript), Some(pending)) => pending <= transcript,
        (None, None) => return false,
    };

    if update_pending {
        let Some(pending) = app.pending_assistant.as_mut() else {
            return false;
        };
        let Some(tool) = pending
            .tools
            .iter_mut()
            .find(|tool| is_unlinked_spawn_for(&tool.card, agent))
        else {
            return false;
        };
        tool.card.subagent_session_id = Some(child_session_id);
        update(&mut tool.card);
        app.refresh_pending();
        return true;
    }

    if let Some((item_index, tool_index)) = transcript_location {
        let mut item = app.transcript.items()[item_index].clone();
        if let TranscriptItem::Assistant { tools, .. } = &mut item {
            let tool = &mut tools[tool_index];
            tool.subagent_session_id = Some(child_session_id);
            update(tool);
        }
        app.transcript.replace_at(item_index, item);
        return true;
    }
    false
}

fn is_unlinked_spawn_for(card: &ToolCardState, agent: &str) -> bool {
    card.subagent_session_id.is_none()
        && matches!(card.tool_name.as_str(), "subagent" | "spawn_agent")
        && card.subagent_name() == agent
}

/// Keeps synthetic child cards in a separate assistant row when no persisted
/// spawn call could be uniquely matched. If parent history supplies a
/// timestamp-derived index, place the card there; otherwise append it without
/// guessing which unrelated spawn call it belongs to.
pub(super) fn insert_child_card_near_spawn(
    app: &mut App,
    card: ToolCardState,
    transcript_index: Option<usize>,
) {
    let item = TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: None,
    };
    if let Some(index) = transcript_index {
        let index = index.min(app.transcript.items().len());
        app.transcript.insert_at(index, item);
        if let Some(pending) = app.pending_assistant.as_mut()
            && pending.transcript_index >= index
        {
            pending.transcript_index += 1;
        }
    } else {
        app.transcript.push(item);
    }
}

fn update_existing_child_card(
    app: &mut App,
    child_session_id: SessionId,
    running: bool,
    success: bool,
    model_id: Option<&str>,
    elapsed: Option<Duration>,
) -> bool {
    let mut found = false;
    for index in 0..app.transcript.items().len() {
        let mut item = app.transcript.items()[index].clone();
        let TranscriptItem::Assistant { tools, .. } = &mut item else {
            continue;
        };
        let mut changed = false;
        for tool in tools {
            if tool.subagent_session_id == Some(child_session_id) {
                apply_restored_metadata(tool, running, success, model_id, elapsed);
                changed = true;
                found = true;
            }
        }
        if changed {
            app.transcript.replace_at(index, item);
        }
    }

    let pending_changed = app.pending_assistant.as_mut().is_some_and(|pending| {
        let mut changed = false;
        for tool in &mut pending.tools {
            if tool.card.subagent_session_id == Some(child_session_id) {
                apply_restored_metadata(&mut tool.card, running, success, model_id, elapsed);
                changed = true;
                found = true;
            }
        }
        changed
    });
    if pending_changed {
        app.refresh_pending();
    }
    found
}

/// Links only when exact prompt evidence identifies one spawn call across the
/// persisted transcript and the live pending row. The pending copy and its
/// transcript row share the same `(row, tool)` coordinate, so they count as
/// one candidate and the pending copy remains authoritative.
fn update_exact_spawn_card(
    app: &mut App,
    child_session_id: SessionId,
    agent: &str,
    task: Option<&str>,
    update: impl FnOnce(&mut ToolCardState),
) -> bool {
    let transcript_candidates = app
        .transcript
        .items()
        .iter()
        .enumerate()
        .flat_map(|(row, item)| {
            let TranscriptItem::Assistant { tools, .. } = item else {
                return Vec::new();
            };
            tools
                .iter()
                .enumerate()
                .filter(|(_, tool)| {
                    tool.subagent_session_id.is_none() && matches_restored_child(tool, agent, task)
                })
                .map(|(tool, _)| (row, tool))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let pending_candidate = app.pending_assistant.as_ref().and_then(|pending| {
        pending
            .tools
            .iter()
            .position(|tool| {
                tool.card.subagent_session_id.is_none()
                    && matches_restored_child(&tool.card, agent, task)
            })
            .map(|tool| (pending.transcript_index, tool))
    });
    let mut candidates = transcript_candidates;
    if let Some(pending) = pending_candidate
        && !candidates.contains(&pending)
    {
        candidates.push(pending);
    }
    let [candidate] = candidates.as_slice() else {
        return false;
    };

    if pending_candidate == Some(*candidate) {
        let Some(pending) = app.pending_assistant.as_mut() else {
            return false;
        };
        let Some(tool) = pending.tools.get_mut(candidate.1) else {
            return false;
        };
        tool.card.subagent_session_id = Some(child_session_id);
        update(&mut tool.card);
        app.refresh_pending();
        return true;
    }

    let mut item = app.transcript.items()[candidate.0].clone();
    if let TranscriptItem::Assistant { tools, .. } = &mut item {
        let Some(tool) = tools.get_mut(candidate.1) else {
            return false;
        };
        tool.subagent_session_id = Some(child_session_id);
        update(tool);
    }
    app.transcript.replace_at(candidate.0, item);
    true
}

fn apply_restored_metadata(
    card: &mut ToolCardState,
    running: bool,
    success: bool,
    model_id: Option<&str>,
    elapsed: Option<Duration>,
) {
    // The durable catalog/report is authoritative. Cold hydration marks a
    // child's status unknown with an output sentinel; clear that marker before
    // rendering a known running/completed/failed state.
    if card.subagent_status_unknown() {
        card.output = None;
    }
    card.completed = !running;
    card.is_error = !running && !success;
    if card.subagent_model_id.is_none() {
        card.subagent_model_id = model_id.map(str::to_string);
    }
    if !running {
        if card.subagent_elapsed.is_none() {
            card.subagent_elapsed =
                elapsed.or_else(|| card.subagent_started_at.map(|started| started.elapsed()));
            if card.subagent_elapsed.is_none() {
                card.finish_subagent_timer();
            }
        }
    } else if card.subagent_started_at.is_none()
        && card.subagent_elapsed.is_none()
        && let Some(elapsed) = elapsed
    {
        card.subagent_started_at = Instant::now().checked_sub(elapsed);
    }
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
