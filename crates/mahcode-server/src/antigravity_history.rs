//! External history sync for Antigravity (`agy`) sessions.
//!
//! Synchronizes turn transcript and tool calls from
//! `~/.gemini/antigravity-cli/brain/<conversation-id>/.system_generated/logs/transcript.jsonl`
//! into the SQLite `messages` and `tool_calls` tables.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use crate::db::{Database, MessageRecord, SessionRecord, ToolCallRecord};
use crate::error::ServerError;
use mahcode_core::{Message, MessageId, Role, SessionId, SessionStatus, TokenUsage};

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
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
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
    /// Set when a `SYSTEM_MESSAGE` step whose content carries `sender=.../task-...`
    /// (an Antigravity background-task completion) appears after the turn already has
    /// assistant content. The turn is a continuation with no user prompt; sync inserts
    /// it as a fresh assistant message keyed by this step's `created_at`.
    pub system_triggered: bool,
    /// Per-turn token usage derived from `PLANNER_RESPONSE` steps: `input_tokens`
    /// is the latest step's context size (`input_tokens + cache_read_tokens`),
    /// while `output_tokens` and `cache_read_tokens` are summed over the turn.
    pub token_usage: Option<TokenUsage>,
}

#[derive(Debug, Clone)]
pub struct ParsedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub result: Option<String>,
    pub is_error: bool,
    pub created_at: DateTime<Utc>,
}

/// Locate the transcript file for a given Antigravity conversation ID.
/// Prefers `transcript_full.jsonl` for complete, untruncated content.
pub fn transcript_path(conv_id: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let mut base = PathBuf::from(home)
        .join(".gemini")
        .join("antigravity-cli")
        .join("brain")
        .join(conv_id)
        .join(".system_generated")
        .join("logs");
    if !base.is_dir() {
        // A locked bot's conversations are kept in its session's directory.
        let data = crate::daemon::default_data_dir();
        base = crate::personal::engine_home::transcript_dir(&data, conv_id)?;
    }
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

/// True when `content` reports the completion of an Antigravity background task:
/// a `sender=` marker followed somewhere by `/task-` (e.g. `sender=<conv>/task-229`).
fn is_background_task_completion(content: &str) -> bool {
    let mut search_from = 0;
    while let Some(start) = content[search_from..].find("sender=") {
        let after = &content[search_from + start + "sender=".len()..];
        if after.contains("/task-") {
            return true;
        }
        search_from += start + "sender=".len();
    }
    false
}

/// True when `content` delivers an agent `send_message` (`[Message] ... sender=<uuid> ...`).
fn is_agent_message_delivery(content: &str) -> bool {
    if !content.contains("[Message]") {
        return false;
    }
    let mut search_from = 0;
    while let Some(start) = content[search_from..].find("sender=") {
        let after = &content[search_from + start + "sender=".len()..];
        let token = after.split_whitespace().next().unwrap_or("");
        if uuid::Uuid::parse_str(token).is_ok() {
            return true;
        }
        search_from += start + "sender=".len();
    }
    false
}

/// Parse `transcript.jsonl` lines into structured turns with tool calls and outputs.
/// Tool-call ids are not namespaced; see [`parse_transcript_reader_for`].
pub fn parse_transcript_reader<R: BufRead>(reader: R) -> Vec<ParsedTurn> {
    parse_transcript_reader_for(reader, "")
}

/// Parse transcript lines with tool-call ids matching the live stream
/// dispatcher: a call `i` of planner step `n` is executed as step `n + 1 + i`,
/// and ids are namespaced by `conversation_id` (empty = legacy `agy-<n>`).
pub fn parse_transcript_reader_for<R: BufRead>(
    reader: R,
    conversation_id: &str,
) -> Vec<ParsedTurn> {
    parse_transcript_reader_with_options(reader, conversation_id, false)
}

/// [`parse_transcript_reader_for`] with optional splitting on agent-to-agent
/// `SYSTEM_MESSAGE` deliveries (used for child subagent transcripts woken by
/// parent `send_message` calls).
pub fn parse_transcript_reader_with_options<R: BufRead>(
    reader: R,
    conversation_id: &str,
    split_agent_messages: bool,
) -> Vec<ParsedTurn> {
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
                system_triggered: false,
                token_usage: None,
            });
            continue;
        }

        if step_type == "SYSTEM_MESSAGE" {
            // An Antigravity background-task completion: content looks like
            // `[Message] ... sender=<conv>/task-229 ... content=Task id "..." finished with result: ...`.
            // When it appears after the turn already has assistant content, close the
            // turn so the next PLANNER_RESPONSE starts a new assistant segment (a
            // continuation with no user prompt).
            if let Some(content) = &step.content {
                let split_bg = is_background_task_completion(content)
                    && current_turn
                        .as_ref()
                        .is_some_and(|turn| !turn.assistant_content.is_empty());
                let split_agent = split_agent_messages
                    && is_agent_message_delivery(content)
                    && current_turn.as_ref().is_some_and(|turn| {
                        !turn.assistant_content.is_empty() || !turn.tool_calls.is_empty()
                    });
                if split_bg || split_agent {
                    if let Some(turn) = current_turn.take() {
                        turns.push(turn);
                    }
                    // Start a new assistant segment (the continuation after the
                    // background task or parent wake-up). It carries no user prompt
                    // and is keyed by this SYSTEM_MESSAGE's created_at so sync can
                    // insert it as a fresh assistant message ordered after the
                    // previous turn.
                    current_turn = Some(ParsedTurn {
                        user_prompt: None,
                        assistant_content: String::new(),
                        assistant_thinking: None,
                        tool_calls: Vec::new(),
                        created_at: step_time,
                        completed_at: step_time,
                        system_triggered: true,
                        token_usage: None,
                    });
                    continue;
                }
            }
        }

        let turn = current_turn.get_or_insert_with(|| ParsedTurn {
            user_prompt: None,
            assistant_content: String::new(),
            assistant_thinking: None,
            tool_calls: Vec::new(),
            created_at: step_time,
            completed_at: step_time,
            system_triggered: false,
            token_usage: None,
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
                if step.input_tokens.is_some()
                    || step.cache_read_tokens.is_some()
                    || step.output_tokens.is_some()
                {
                    let step_ctx = step
                        .input_tokens
                        .unwrap_or(0)
                        .saturating_add(step.cache_read_tokens.unwrap_or(0));
                    let usage = turn.token_usage.get_or_insert_with(TokenUsage::default);
                    if step.input_tokens.is_some() || step.cache_read_tokens.is_some() {
                        usage.input_tokens = step_ctx;
                    }
                    usage.output_tokens = usage
                        .output_tokens
                        .saturating_add(step.output_tokens.unwrap_or(0));
                    usage.cache_read_tokens = usage
                        .cache_read_tokens
                        .saturating_add(step.cache_read_tokens.unwrap_or(0));
                }
                if let Some(calls) = step.tool_calls {
                    for (idx, tc) in calls.into_iter().enumerate() {
                        let id = crate::external_stream::engine_call_id(
                            crate::dispatch_external::ExternalEngineKind::Antigravity,
                            conversation_id,
                            step.step_index + 1 + idx,
                        );
                        turn.tool_calls.push(ParsedToolCall {
                            id,
                            name: tc.name,
                            arguments: decode_transcript_args(tc.args),
                            result: None,
                            is_error: false,
                            created_at: step_time,
                        });
                    }
                }
            }
            "GENERIC" => {
                // Results arrive in call order: attach to the call executed as
                // this step, else to the oldest call still without a result.
                if let Some(content) = step.content {
                    let own_id = crate::external_stream::engine_call_id(
                        crate::dispatch_external::ExternalEngineKind::Antigravity,
                        conversation_id,
                        step.step_index,
                    );
                    let target = match turn.tool_calls.iter().position(|t| t.id == own_id) {
                        Some(pos) => Some(pos),
                        None => turn.tool_calls.iter().position(|t| t.result.is_none()),
                    };
                    if let Some(pos) = target {
                        turn.tool_calls[pos].result = Some(content);
                        turn.tool_calls[pos].is_error = step.status.as_deref() == Some("ERROR");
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

/// Repair tool calls persisted live with truncated arguments.
///
/// Antigravity streams tool parameters progressively; the live dispatcher
/// persists whatever has arrived at `ToolStarted`, so `edit_file` may end up
/// stored as `{"Path": ...}` without `Target`/`Replacement`. The transcript on
/// disk is authoritative: when a stored call has the same id, and its
/// arguments are a strict subset of the transcript's arguments, the stored
/// record is replaced wholesale (including the fuller arguments).
fn repair_truncated_tool_calls(db: &Database, session_id: &SessionId, turns: &[ParsedTurn]) {
    let transcript_args: HashMap<String, &Value> = turns
        .iter()
        .flat_map(|t| &t.tool_calls)
        .map(|tc| (tc.id.clone(), &tc.arguments))
        .collect();
    if transcript_args.is_empty() {
        return;
    }
    let Ok(stored) = db.list_tool_calls(session_id) else {
        return;
    };
    for call in stored {
        let Some(transcript) = transcript_args.get(&call.id) else {
            continue;
        };
        if !args_are_strict_subset(&call.arguments, transcript) {
            continue;
        }
        let repaired = ToolCallRecord {
            arguments: (*transcript).clone(),
            ..call.clone()
        };
        let _ = db.insert_tool_call(&repaired);
    }
}

/// Antigravity's `transcript.jsonl` stores each tool argument value as a
/// JSON-encoded string (e.g. `"\"/path\""`, `"true"`, `"5000"`). Unwrap those
/// per-field values back to native JSON while leaving plain strings intact.
fn decode_transcript_args(args: Value) -> Value {
    let Value::Object(map) = args else {
        return args;
    };
    let decoded = map
        .into_iter()
        .map(|(k, v)| {
            let v = match v {
                Value::String(ref s) => serde_json::from_str::<Value>(s).unwrap_or(v),
                other => other,
            };
            (k, v)
        })
        .collect();
    Value::Object(decoded)
}

/// True when `partial` is an object whose entries all match (or are a string
/// prefix of) the entries under the same keys in `full`, and `full` has at
/// least one extra key.
fn args_are_strict_subset(partial: &Value, full: &Value) -> bool {
    let (Some(partial), Some(full)) = (partial.as_object(), full.as_object()) else {
        return false;
    };
    if partial.len() >= full.len() {
        return false;
    }
    partial.iter().all(|(key, value)| match full.get(key) {
        Some(full_val) if full_val == value => true,
        Some(Value::String(full_s)) => value
            .as_str()
            .is_some_and(|partial_s| full_s.starts_with(partial_s)),
        _ => false,
    })
}

/// Return the latest context window size (`input_tokens + cache_read_tokens`
/// of the most recent `PLANNER_RESPONSE`) from the Antigravity transcript on disk.
pub fn latest_context_tokens(conv_id: &str) -> Option<u64> {
    let path = transcript_path(conv_id)?;
    latest_context_tokens_from_path(&path)
}

/// [`latest_context_tokens`] for an explicit transcript path.
pub fn latest_context_tokens_from_path(path: &Path) -> Option<u64> {
    let file = File::open(path).ok()?;
    let turns = parse_transcript_reader(BufReader::new(file));
    turns
        .iter()
        .rev()
        .find_map(|t| t.token_usage.as_ref().map(|u| u.input_tokens))
        .filter(|&n| n > 0)
}

/// Look up the decoded arguments for a single tool call id from the
/// Antigravity transcript on disk (used when live `stream-json` only streamed
/// partial parameters before `DONE`).
pub fn lookup_tool_call_args(conv_id: &str, call_id: &str) -> Option<Value> {
    let path = transcript_path(conv_id)?;
    lookup_tool_call_args_from_path(&path, conv_id, call_id)
}

/// [`lookup_tool_call_args`] for an explicit transcript path.
pub fn lookup_tool_call_args_from_path(
    path: &Path,
    conv_id: &str,
    call_id: &str,
) -> Option<Value> {
    let file = File::open(path).ok()?;
    let turns = parse_transcript_reader_for(BufReader::new(file), conv_id);
    turns
        .into_iter()
        .flat_map(|t| t.tool_calls)
        .find(|tc| tc.id == call_id)
        .map(|tc| tc.arguments)
}

fn repair_turn_token_usage(
    db: &Database,
    msg: &MessageRecord,
    transcript_usage: &TokenUsage,
) {
    if transcript_usage.input_tokens == 0 {
        return;
    }
    let needs_repair = match &msg.token_usage {
        Some(stored) => {
            stored.input_tokens != transcript_usage.input_tokens
                || stored.cache_read_tokens > transcript_usage.cache_read_tokens
        }
        None => true,
    };
    if !needs_repair {
        return;
    }
    let repaired = match &msg.token_usage {
        Some(stored) if stored.cache_read_tokens <= transcript_usage.cache_read_tokens => {
            // Live turn already stored per-turn delta; only fix input_tokens.
            TokenUsage {
                input_tokens: transcript_usage.input_tokens,
                ..*stored
            }
        }
        _ => *transcript_usage,
    };
    let _ = db.update_message_token_usage(&msg.id, &repaired);
}

/// Synchronize Antigravity transcript history into the database for the given session.
/// Returns the number of assistant messages inserted.
///
/// Idempotent: each transcript turn is matched to the mahcode user message
/// it answers; turns already persisted live are left alone, sync-written rows
/// are found again by their stable timestamp, and tool calls map by position
/// so ids from older schemes never duplicate.
pub fn sync_antigravity_history(
    db: &Database,
    session_id: &SessionId,
    conv_id: &str,
) -> Result<usize, ServerError> {
    let Some(path) = transcript_path(conv_id) else {
        return Ok(0);
    };
    sync_antigravity_history_from_path(db, session_id, conv_id, &path)
}

/// [`sync_antigravity_history`] for an explicit transcript file.
pub fn sync_antigravity_history_from_path(
    db: &Database,
    session_id: &SessionId,
    conv_id: &str,
    path: &Path,
) -> Result<usize, ServerError> {
    let Ok(file) = File::open(path) else {
        return Ok(0);
    };
    let is_child = db
        .get_session(session_id)
        .ok()
        .flatten()
        .is_some_and(|s| s.parent_session_id.is_some());
    let turns: Vec<ParsedTurn> =
        parse_transcript_reader_with_options(BufReader::new(file), conv_id, is_child)
        .into_iter()
        .filter(|t| {
            !t.assistant_content.is_empty()
                || t.assistant_thinking.is_some()
                || !t.tool_calls.is_empty()
        })
        .collect();
    if turns.is_empty() {
        return Ok(0);
    }
    repair_truncated_tool_calls(db, session_id, &turns);

    let messages = db.list_messages(session_id)?;
    let users = match_turn_prompts(&turns, &messages);
    let mut synced_count = 0;
    // Newest timestamp among engine messages inserted by this sync.
    let mut newest_synced: Option<chrono::DateTime<chrono::Utc>> = None;

    for (turn, user_pos) in turns.into_iter().zip(users) {
        // A system-triggered continuation (a background task woke the model after
        // a turn already had assistant content) has no user prompt: it is keyed by
        // the SYSTEM_MESSAGE step's `created_at` and inserted as a fresh assistant
        // message ordered after the previous turn.
        if turn.system_triggered {
            let key = turn.created_at;
            let existing = messages
                .iter()
                .find(|m| m.role == Role::Assistant && m.created_at == key);
            match existing {
                Some(existing) => {
                    let grew = turn.assistant_content.len() > existing.content.len()
                        && turn
                            .assistant_content
                            .starts_with(existing.content.as_str());
                    if existing.content.is_empty() && !turn.assistant_content.is_empty() || grew {
                        let _ = db.update_message_content(
                            &existing.id,
                            &turn.assistant_content,
                            turn.assistant_thinking.as_deref(),
                            None,
                        );
                    }
                    for (pos, tc) in turn.tool_calls.into_iter().enumerate() {
                        let record = match existing.tool_calls.get(pos) {
                            Some(known) if known.result.is_some() || tc.result.is_none() => {
                                continue
                            }
                            Some(known) => ToolCallRecord {
                                result: tc.result,
                                is_error: tc.is_error,
                                ..known.clone()
                            },
                            None => ToolCallRecord {
                                id: tc.id,
                                session_id: *session_id,
                                message_id: Some(existing.id),
                                tool_name: tc.name,
                                arguments: tc.arguments,
                                result: tc.result,
                                is_error: tc.is_error,
                                duration_ms: None,
                                created_at: tc.created_at,
                            },
                        };
                        let _ = db.insert_tool_call(&record);
                    }
                    continue;
                }
                None => {
                    let mut assistant = Message::assistant(*session_id, &turn.assistant_content);
                    assistant.thinking = turn.assistant_thinking.clone();
                    assistant.token_usage = turn.token_usage;
                    assistant.created_at = key;
                    db.insert_message(&assistant)?;
                    synced_count += 1;
                    newest_synced = newest_synced.max(Some(key));
                    let assistant_id = assistant.id;
                    for tc in turn.tool_calls {
                        let record = ToolCallRecord {
                            id: tc.id,
                            session_id: *session_id,
                            message_id: Some(assistant_id),
                            tool_name: tc.name,
                            arguments: tc.arguments,
                            result: tc.result,
                            is_error: tc.is_error,
                            duration_ms: None,
                            created_at: tc.created_at,
                        };
                        let _ = db.insert_tool_call(&record);
                    }
                    continue;
                }
            }
        }

        // Sync-written rows are keyed by a stable timestamp: the turn start,
        // nudged just after the prompt it answers so it always lists below it.
        let key = match user_pos {
            Some(pos) => turn
                .created_at
                .max(messages[pos].created_at + chrono::Duration::microseconds(1)),
            None => turn.created_at,
        };
        // Assistant rows answering the matched prompt (live-persisted turns
        // may be split into several step messages).
        let group: Vec<&MessageRecord> = user_pos
            .map(|pos| {
                messages[pos + 1..]
                    .iter()
                    .take_while(|m| m.role != Role::User)
                    .filter(|m| m.role == Role::Assistant)
                    .collect()
            })
            .unwrap_or_default();
        let existing = messages
            .iter()
            .find(|m| m.role == Role::Assistant && m.created_at == key)
            .or(match group.as_slice() {
                [single] => Some(*single),
                _ => None,
            });
        if existing.is_none() && group.len() > 1 {
            // Persisted live, step by step: repair token_usage on the final
            // step message if it stored cumulative Antigravity `result.usage`.
            if let (Some(last_msg), Some(usage)) = (group.last(), turn.token_usage.as_ref()) {
                repair_turn_token_usage(db, last_msg, usage);
            }
            continue;
        }
        let (assistant_id, known_calls) = match existing {
            Some(existing) => {
                let grew = turn.assistant_content.len() > existing.content.len()
                    && turn
                        .assistant_content
                        .starts_with(existing.content.as_str());
                if existing.content.is_empty() && !turn.assistant_content.is_empty() || grew {
                    let _ = db.update_message_content(
                        &existing.id,
                        &turn.assistant_content,
                        turn.assistant_thinking
                            .as_deref()
                            .or(existing.thinking.as_deref()),
                        None,
                    );
                }
                if let Some(usage) = turn.token_usage.as_ref() {
                    repair_turn_token_usage(db, existing, usage);
                }
                (existing.id, existing.tool_calls.clone())
            }
            None => {
                let mut assistant = Message::assistant(*session_id, &turn.assistant_content);
                assistant.thinking = turn.assistant_thinking.clone();
                assistant.token_usage = turn.token_usage;
                assistant.created_at = key;
                db.insert_message(&assistant)?;
                synced_count += 1;
                newest_synced = newest_synced.max(Some(key));
                (assistant.id, Vec::new())
            }
        };

        for (pos, tc) in turn.tool_calls.into_iter().enumerate() {
            let record = match known_calls.get(pos) {
                // Already persisted (possibly under a legacy id): only fill in
                // a result that arrived since.
                Some(known) if known.result.is_some() || tc.result.is_none() => continue,
                Some(known) => ToolCallRecord {
                    result: tc.result,
                    is_error: tc.is_error,
                    ..known.clone()
                },
                None => ToolCallRecord {
                    id: tc.id,
                    session_id: *session_id,
                    message_id: Some(assistant_id),
                    tool_name: tc.name,
                    arguments: tc.arguments,
                    result: tc.result,
                    is_error: tc.is_error,
                    duration_ms: None,
                    created_at: tc.created_at,
                },
            };
            let _ = db.insert_tool_call(&record);
        }
    }

    // Engine-produced messages written after the turn's sync stamp (a
    // self-woken reply) must not be replayed to the engine as catch-up.
    // Advance only up to the newest synced engine message, never to "now":
    // native turns made before a late sync must still be replayed.
    if let Some(newest) = newest_synced {
        let _ = db.touch_engine_sync(
            session_id,
            crate::dispatch_external::ExternalEngineKind::Antigravity.key(),
            newest,
        );
    }
    Ok(synced_count)
}

/// For each turn, the index in `messages` of the user message it answers.
/// Matched newest-first so a history-replay preamble (which quotes earlier
/// prompts) binds to the prompt that triggered it, not to older ones.
fn match_turn_prompts(turns: &[ParsedTurn], messages: &[MessageRecord]) -> Vec<Option<usize>> {
    let user_positions: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == Role::User && !m.content.trim().is_empty())
        .map(|(i, _)| i)
        .collect();
    let mut matched = vec![None; turns.len()];
    let mut cursor = user_positions.len();
    for (t, turn) in turns.iter().enumerate().rev() {
        let Some(prompt) = turn.user_prompt.as_deref() else {
            continue;
        };
        if let Some(k) = (0..cursor)
            .rev()
            .find(|&k| prompt.contains(messages[user_positions[k]].content.trim()))
        {
            matched[t] = Some(user_positions[k]);
            cursor = k;
        }
    }
    // `invoke_subagent` transcripts begin with a `SYSTEM_MESSAGE` rather than
    // `USER_INPUT`, so the initial turn has `user_prompt: None`. Pair it with
    // the unmatched initial `User` prompt row so the synced assistant message
    // sorts after it and matches any live-persisted assistant row.
    if let Some(first_turn) = turns.first()
        && first_turn.user_prompt.is_none()
        && !first_turn.system_triggered
        && cursor > 0
    {
        matched[0] = Some(user_positions[0]);
    }
    matched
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
        // Synthetic read-only record for an Antigravity-owned transcript on disk, not a SQLite binding.
        inference_session_id: Some(format!("agy:{session_id}")),
        created_at,
        updated_at,
        status_changed_at: None,
        pinned_at: None,
        archived_at: None,
        ttl_seconds: None,
        automation_id: None,
        external_model: None,
        external_synced_at: None,
        working_dir: None,
        last_engine: None,
        migration_strategy: None,
        migration_summary_model: None,
        owner_session_id: None,
        hidden: false,
        permission_mode: None,
        workspace_id: None,
        last_read_at: None,
        unread: false,
        attention: None,
        quota_blocked: None,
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
    let turns = parse_transcript_reader_with_options(
        BufReader::new(file),
        &session_id.to_string(),
        true,
    );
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
                    is_error: tc.is_error,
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
