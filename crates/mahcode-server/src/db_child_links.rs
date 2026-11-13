//! Links persisted `subagent` / `spawn_agent` tool calls to the child
//! sessions they spawned, so history clients can open a foreground child's
//! transcript after a reload.
//!
//! Background spawns already return `child_session_id` in their JSON result.
//! Foreground spawns return only the child's final text, and the spawning
//! `call_id` is not stored with the child row. Every child, however, stores
//! its trimmed task as its first user message before it runs, so a call is
//! matched to the earliest unused direct child whose initial prompt equals the
//! call's `prompt` (or `task`) argument.

use std::collections::HashSet;

use rusqlite::params;
use uuid::Uuid;

use mahcode_core::SessionId;

use super::{Database, MessageRecord, ServerError};

/// A direct child session and the task it was spawned with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildSpawn {
    pub session_id: SessionId,
    /// First persisted user message (the trimmed spawn task), if any.
    pub initial_prompt: Option<String>,
}

const SUBAGENT_TOOLS: [&str; 2] = ["subagent", "spawn_agent"];

impl Database {
    /// Direct children of `parent_session_id`, oldest first, with their
    /// initial prompts.
    pub fn list_child_spawns(
        &self,
        parent_session_id: &SessionId,
    ) -> Result<Vec<ChildSpawn>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT s.id,
                    (SELECT m.content FROM messages m
                     WHERE m.session_id = s.id AND m.role = 'user'
                     ORDER BY m.created_at, m.rowid LIMIT 1)
             FROM sessions s
             WHERE s.parent_session_id = ?1
             ORDER BY s.created_at, s.rowid",
        )?;
        let rows = statement.query_map(params![parent_session_id.0], |row| {
            Ok(ChildSpawn {
                session_id: SessionId(row.get::<_, Uuid>(0)?),
                initial_prompt: row.get::<_, Option<String>>(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

fn background_child_id(result: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(result?).ok()?;
    if value.get("status")?.as_str()? != "spawned" || value.get("mode")?.as_str()? != "background" {
        return None;
    }
    value.get("child_session_id")?.as_str().map(str::to_string)
}

fn spawn_prompt(arguments: &serde_json::Value) -> Option<&str> {
    let arguments = arguments.as_object()?;
    ["prompt", "task"]
        .iter()
        .filter_map(|key| arguments.get(*key)?.as_str())
        .map(str::trim)
        .find(|text| !text.is_empty())
}

/// For every tool call in `messages` (in order), the child session it spawned
/// when known. The result has one entry per message, each with one entry per
/// tool call. Background calls keep the id from their own result.
pub fn link_spawned_children(
    messages: &[MessageRecord],
    children: &[ChildSpawn],
) -> Vec<Vec<Option<String>>> {
    let mut used: HashSet<String> = messages
        .iter()
        .flat_map(|message| &message.tool_calls)
        .filter_map(|call| background_child_id(call.result.as_deref()))
        .collect();
    messages
        .iter()
        .map(|message| {
            message
                .tool_calls
                .iter()
                .map(|call| {
                    if !SUBAGENT_TOOLS.contains(&call.tool_name.as_str()) {
                        return None;
                    }
                    if let Some(id) = background_child_id(call.result.as_deref()) {
                        return Some(id);
                    }
                    let prompt = spawn_prompt(&call.arguments)?;
                    let child = children.iter().find(|child| {
                        !used.contains(&child.session_id.0.to_string())
                            && child.initial_prompt.as_deref().map(str::trim) == Some(prompt)
                    })?;
                    let id = child.session_id.0.to_string();
                    used.insert(id.clone());
                    Some(id)
                })
                .collect()
        })
        .collect()
}

/// Serialize `messages` with a `child_session_id` field added to every
/// subagent tool call whose child is known.
pub fn messages_with_child_links(
    messages: &[MessageRecord],
    children: &[ChildSpawn],
) -> Result<serde_json::Value, serde_json::Error> {
    let links = link_spawned_children(messages, children);
    let mut value = serde_json::to_value(messages)?;
    if let Some(array) = value.as_array_mut() {
        for (message, message_links) in array.iter_mut().zip(links) {
            let Some(calls) = message
                .get_mut("tool_calls")
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            for (call, link) in calls.iter_mut().zip(message_links) {
                if let (Some(id), Some(object)) = (link, call.as_object_mut()) {
                    object.insert("child_session_id".into(), serde_json::Value::String(id));
                }
            }
        }
    }
    Ok(value)
}
