//! External history sync for Antigravity (`agy`) sessions.
//!
//! Synchronizes turn transcript and tool calls from
//! `~/.gemini/antigravity-cli/brain/<conversation-id>/.system_generated/logs/transcript.jsonl`
//! into the SQLite `messages` and `tool_calls` tables.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use crate::db::{Database, MessageRecord, SessionRecord, ToolCallRecord};
use crate::error::ServerError;
use mahcode_core::{Message, MessageId, Role, SessionId, SessionStatus};

#[derive(Debug, Clone, Deserialize)]
pub struct TranscriptStep {
    pub step_index: usize,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(rename = "type")]
    pub step_type: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<TranscriptToolCall>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TranscriptToolCall {
    pub name: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone)]
pub struct ParsedTurn {
    pub user_prompt: Option<String>,
    pub assistant_content: String,
    pub assistant_thinking: Option<String>,
    pub tool_calls: Vec<ParsedToolCall>,
    pub created_at: DateTime<Utc>,
    pub completed_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ParsedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub result: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Locate the transcript file for a given Antigravity conversation ID.
/// Prefers `transcript_full.jsonl` for complete, untruncated content.
pub fn transcript_path(conv_id: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let base = PathBuf::from(home)
        .join(".gemini")
        .join("antigravity-cli")
        .join("brain")
        .join(conv_id)
        .join(".system_generated")
        .join("logs");
    let full = base.join("transcript_full.jsonl");
    if full.exists() {
        return Some(full);
    }
    let compact = base.join("transcript.jsonl");
    compact.exists().then_some(compact)
}

fn parse_step_timestamp(created_at: Option<&str>) -> DateTime<Utc> {
    created_at
        .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(Utc::now)
}

/// Parse `transcript.jsonl` lines into structured turns with tool calls and outputs.
pub fn parse_transcript_reader<R: BufRead>(reader: R) -> Vec<ParsedTurn> {
    let mut turns: Vec<ParsedTurn> = Vec::new();
    let mut current_turn: Option<ParsedTurn> = None;

    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => continue,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let step: TranscriptStep = match serde_json::from_str(trimmed) {
            Ok(s) => s,
            Err(_) => continue,
        };

        let step_type = step.step_type.as_deref().unwrap_or("");
        let step_time = parse_step_timestamp(step.created_at.as_deref());

        if step_type == "USER_INPUT" {
            if let Some(turn) = current_turn.take() {
                turns.push(turn);
            }
            let content = step.content.clone();
            current_turn = Some(ParsedTurn {
                user_prompt: content,
                assistant_content: String::new(),
                assistant_thinking: None,
                tool_calls: Vec::new(),
                created_at: step_time,
                completed_at: step_time,
            });
            continue;
        }

        let turn = current_turn.get_or_insert_with(|| ParsedTurn {
            user_prompt: None,
            assistant_content: String::new(),
            assistant_thinking: None,
            tool_calls: Vec::new(),
            created_at: step_time,
            completed_at: step_time,
        });
        turn.completed_at = step_time;

        match step_type {
            "PLANNER_RESPONSE" => {
                if let Some(delta) = step.content {
                    turn.assistant_content.push_str(&delta);
                }
                if let Some(thinking) = step.thinking {
                    let acc = turn.assistant_thinking.get_or_insert_with(String::new);
                    acc.push_str(&thinking);
                }
                if let Some(calls) = step.tool_calls {
                    for (idx, tc) in calls.into_iter().enumerate() {
                        let id = if idx == 0 {
                            format!("agy-{}", step.step_index)
                        } else {
                            format!("agy-{}-{}", step.step_index, idx)
                        };
                        turn.tool_calls.push(ParsedToolCall {
                            id,
                            name: tc.name,
                            arguments: tc.args,
                            result: None,
                            created_at: step_time,
                        });
                    }
                }
            }
            "GENERIC" => {
                // Attach output to the latest tool call that doesn't have a result yet
                if let Some(content) = step.content {
                    if let Some(target) = turn.tool_calls.iter_mut().rev().find(|t| t.result.is_none()) {
                        target.result = Some(content);
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(turn) = current_turn {
        turns.push(turn);
    }

    turns
}

/// Synchronize Antigravity transcript history into the database for the given session.
/// Returns the number of assistant messages inserted or updated.
pub fn sync_antigravity_history(
    db: &Database,
    session_id: &SessionId,
    conv_id: &str,
) -> Result<usize, ServerError> {
    let path = match transcript_path(conv_id) {
        Some(p) => p,
        None => return Ok(0),
    };

    let file = match File::open(&path) {
        Ok(f) => f,
        Err(_) => return Ok(0),
    };

    let turns = parse_transcript_reader(BufReader::new(file));
    if turns.is_empty() {
        return Ok(0);
    }

    let existing_messages = db.list_messages(session_id)?;
    let assistant_messages: Vec<crate::db::MessageRecord> = existing_messages
        .into_iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();

    let mut synced_count = 0;

    for (turn_idx, turn) in turns.into_iter().enumerate() {
        if turn.assistant_content.is_empty()
            && turn.assistant_thinking.is_none()
            && turn.tool_calls.is_empty()
        {
            continue;
        }

        let assistant_id = if let Some(existing) = assistant_messages.get(turn_idx) {
            if existing.content.is_empty() && !turn.assistant_content.is_empty() {
                let _ = db.update_message_content(
                    &existing.id,
                    &turn.assistant_content,
                    turn.assistant_thinking.as_deref().or(existing.thinking.as_deref()),
                    Some(turn.completed_at),
                );
            }
            existing.id
        } else {
            let mut assistant = Message::assistant(*session_id, &turn.assistant_content);
            assistant.id = MessageId::new();
            assistant.thinking = turn.assistant_thinking;
            assistant.created_at = turn.completed_at;
            db.insert_message(&assistant)?;
            synced_count += 1;
            assistant.id
        };

        // Populate any missing tool call records
        for tc in turn.tool_calls {
            let record = ToolCallRecord {
                id: tc.id,
                session_id: *session_id,
                message_id: Some(assistant_id),
                tool_name: tc.name,
                arguments: tc.arguments,
                result: tc.result,
                is_error: false,
                duration_ms: None,
                created_at: tc.created_at,
            };
            let _ = db.insert_tool_call(&record);
        }
    }

    Ok(synced_count)
}

/// Read a synthetic read-only [`SessionRecord`] for an Antigravity `invoke_subagent`
/// child conversation whose transcript lives on disk rather than in SQLite.
pub fn read_antigravity_subagent_session(session_id: SessionId) -> Option<SessionRecord> {
    let path = transcript_path(&session_id.to_string())?;
    read_antigravity_subagent_session_from_path(session_id, &path)
}

/// Read a synthetic read-only [`SessionRecord`] from a specific transcript file path.
pub fn read_antigravity_subagent_session_from_path(
    session_id: SessionId,
    path: &Path,
) -> Option<SessionRecord> {
    let file = File::open(path).ok()?;
    let turns = parse_transcript_reader(BufReader::new(file));
    let created_at = turns.first().map(|t| t.created_at).unwrap_or_else(Utc::now);
    let updated_at = turns
        .last()
        .map(|t| t.completed_at)
        .unwrap_or_else(Utc::now);

    Some(SessionRecord {
        id: session_id,
        project_id: "antigravity".to_string(),
        parent_session_id: None,
        agent: "subagent".to_string(),
        title: None,
        status: SessionStatus::Idle,
        selected_model: None,
        model_selected_at: None,
        last_outcome: None,
        opencode_session_id: Some(format!("agy:{session_id}")),
        created_at,
        updated_at,
        status_changed_at: None,
        pinned_at: None,
        archived_at: None,
        ttl_seconds: None,
        automation_id: None,
    })
}

/// Read persisted-style [`MessageRecord`]s for an Antigravity `invoke_subagent`
/// child conversation whose transcript lives on disk rather than in SQLite.
pub fn read_antigravity_subagent_messages(session_id: SessionId) -> Option<Vec<MessageRecord>> {
    let path = transcript_path(&session_id.to_string())?;
    read_antigravity_subagent_messages_from_path(session_id, &path)
}

/// Read [`MessageRecord`]s from a specific Antigravity transcript file path.
pub fn read_antigravity_subagent_messages_from_path(
    session_id: SessionId,
    path: &Path,
) -> Option<Vec<MessageRecord>> {
    let file = File::open(path).ok()?;
    let turns = parse_transcript_reader(BufReader::new(file));
    let mut messages = Vec::new();

    for turn in turns {
        if let Some(prompt) = turn.user_prompt {
            messages.push(MessageRecord {
                id: MessageId::new(),
                session_id,
                role: Role::User,
                content: prompt,
                thinking: None,
                token_usage: None,
                created_at: turn.created_at,
                tool_calls: Vec::new(),
            });
        }

        if !turn.assistant_content.is_empty()
            || turn.assistant_thinking.is_some()
            || !turn.tool_calls.is_empty()
        {
            let assistant_id = MessageId::new();
            let tool_calls = turn
                .tool_calls
                .into_iter()
                .map(|tc| ToolCallRecord {
                    id: tc.id,
                    session_id,
                    message_id: Some(assistant_id),
                    tool_name: tc.name,
                    arguments: tc.arguments,
                    result: tc.result,
                    is_error: false,
                    duration_ms: None,
                    created_at: tc.created_at,
                })
                .collect();

            messages.push(MessageRecord {
                id: assistant_id,
                session_id,
                role: Role::Assistant,
                content: turn.assistant_content,
                thinking: turn.assistant_thinking,
                token_usage: None,
                created_at: turn.completed_at,
                tool_calls,
            });
        }
    }

    Some(messages)
}

#[cfg(test)]
#[path = "antigravity_history_tests.rs"]
mod antigravity_history_tests;
