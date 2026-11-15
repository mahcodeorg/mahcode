//! External autonomous engine dispatcher for `mahcode-server`.
//!
//! Handles sessions whose agent engine lives outside mahcode's standard
//! runner loop (such as Google DeepMind Antigravity `agy`). Instead of
//! injecting mahcode's internal manager system prompts or native tools,
//! this dispatcher:
//! 1. Spawns the external engine CLI anchored to the session's `workspace_root`.
//! 2. Feeds the user prompt and streams line-delimited JSON events.
//! 3. Translates engine events into native [`SystemEvent`]s:
//!    - Thinking deltas -> [`SystemEvent::ThinkingDelta`]
//!    - Tool starts -> [`SystemEvent::ToolCallStarted`]
//!    - Tool results -> [`SystemEvent::ToolCallCompleted`]
//!    - Content deltas -> [`SystemEvent::ContentDelta`]
//! 4. Persists the final assistant turn with full thinking and tool call history
//!    into SQLite so Desktop, Mobile, and TUI apps have instant, durable history.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Instant;

use chrono::Utc;
use mahcode_agent::runner::{CancellationToken, SteerInput};
use mahcode_agent::SkillRegistry;
use mahcode_core::{Message, MessageId, SessionId, SessionStatus, SystemEvent, TokenUsage, ToolCall};
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::AppState;
use crate::db::{SessionRecord, ToolCallRecord};

/// Supported external CLI autonomous engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalEngineKind {
    Antigravity,
    ClaudeCode,
}

impl ExternalEngineKind {
    pub fn binary_name(&self) -> &str {
        match self {
            Self::Antigravity => "agy",
            Self::ClaudeCode => "claude",
        }
    }

    pub fn prefix(&self) -> &str {
        match self {
            Self::Antigravity => "agy:",
            Self::ClaudeCode => "claude:",
        }
    }
}

/// Locates the `claude` CLI binary if installed.
pub fn find_claude_binary() -> Option<std::path::PathBuf> {
    if let Ok(path) = std::env::var("MAHCODE_CLAUDE_BIN") {
        let p = std::path::PathBuf::from(path);
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("claude");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::var("HOME").ok().map(std::path::PathBuf::from) {
        let candidate = home.join(".local/bin/claude");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    for standard in ["/usr/local/bin/claude", "/opt/homebrew/bin/claude"] {
        let candidate = std::path::PathBuf::from(standard);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Detects if the current turn should be handled by an external engine.
pub fn detect_external_engine(
    model: Option<&str>,
    agent: &str,
    session_model: Option<&str>,
) -> Option<ExternalEngineKind> {
    if let Some(m) = model {
        let lower = m.to_ascii_lowercase();
        if lower.starts_with("antigravity/") || lower.starts_with("agy/") {
            return Some(ExternalEngineKind::Antigravity);
        }
        if lower.starts_with("claude-code/") || lower.starts_with("claude-cli/") {
            return Some(ExternalEngineKind::ClaudeCode);
        }
        // Explicit native model requested (e.g. opencode-go, wirellm, anthropic, openai)
        return None;
    }

    if let Some(sm) = session_model {
        let lower = sm.to_ascii_lowercase();
        if lower.starts_with("antigravity/") || lower.starts_with("agy/") {
            return Some(ExternalEngineKind::Antigravity);
        }
        if lower.starts_with("claude-code/") || lower.starts_with("claude-cli/") {
            return Some(ExternalEngineKind::ClaudeCode);
        }
    }

    let lower_agent = agent.to_ascii_lowercase();
    if lower_agent == "antigravity" || lower_agent == "agy" || lower_agent.starts_with("antigravity-") {
        return Some(ExternalEngineKind::Antigravity);
    }
    if lower_agent == "claude-code" || lower_agent == "claude-cli" || lower_agent.starts_with("claude-code-") {
        return Some(ExternalEngineKind::ClaudeCode);
    }

    None
}

/// Returns true if the given agent name should be dispatched via an external engine.
pub fn is_external_agent(agent: &str) -> bool {
    let lower = agent.to_ascii_lowercase();
    lower == "antigravity"
        || lower == "agy"
        || lower.starts_with("antigravity-")
        || lower == "claude-code"
        || lower == "claude-cli"
        || lower.starts_with("claude-code-")
}

/// Parsed event from an external engine's NDJSON stream.
#[derive(Debug, PartialEq, Clone)]
pub enum ExternalEngineEvent {
    Init {
        conversation_id: Option<String>,
    },
    ToolStarted {
        step_index: usize,
        tool_name: String,
        parameters: serde_json::Value,
    },
    ToolCompleted {
        step_index: usize,
        tool_name: String,
        output: String,
        duration_seconds: Option<f64>,
    },
    ThinkingDelta {
        delta: String,
    },
    ContentDelta {
        delta: String,
    },
    Result {
        response: String,
        status: String,
        usage: Option<TokenUsage>,
    },
}

#[derive(Deserialize)]
struct RawEvent {
    event: Option<String>,
    conversation_id: Option<String>,
    step_update: Option<RawStepUpdate>,
    result: Option<RawResult>,
}

#[derive(Deserialize)]
struct RawStepUpdate {
    step_index: Option<usize>,
    step_type: Option<String>,
    state: Option<String>,
    tool_name: Option<String>,
    tool_info: Option<RawToolInfo>,
    text_delta: Option<String>,
    thought: Option<String>,
}

#[derive(Deserialize)]
struct RawToolInfo {
    parameters: Option<serde_json::Value>,
    output: Option<String>,
}

#[derive(Deserialize)]
struct RawResult {
    response: Option<String>,
    status: Option<String>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    thinking_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
}

/// Parse a single line of NDJSON from `agy --output-format stream-json`.
pub fn parse_external_stream_line(line: &str) -> Option<ExternalEngineEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let parsed: RawEvent = serde_json::from_str(trimmed).ok()?;
    let event_type = parsed.event.as_deref().unwrap_or("");

    match event_type {
        "init" => Some(ExternalEngineEvent::Init {
            conversation_id: parsed.conversation_id,
        }),
        "step_update" => {
            let update = parsed.step_update?;
            let step_type = update.step_type.as_deref().unwrap_or("");
            let state = update.state.as_deref().unwrap_or("");
            let step_index = update.step_index.unwrap_or(0);

            if step_type == "tool" {
                let tool_name = update.tool_name.unwrap_or_else(|| "tool".to_string());
                let tool_info = update.tool_info.unwrap_or(RawToolInfo {
                    parameters: None,
                    output: None,
                });

                if state == "ACTIVE" {
                    return Some(ExternalEngineEvent::ToolStarted {
                        step_index,
                        tool_name,
                        parameters: tool_info.parameters.unwrap_or_else(|| serde_json::json!({})),
                    });
                } else if state == "DONE" {
                    return Some(ExternalEngineEvent::ToolCompleted {
                        step_index,
                        tool_name,
                        output: tool_info.output.unwrap_or_default(),
                        duration_seconds: None,
                    });
                }
            } else if step_type == "agent_response" {
                if let Some(thought) = update.thought {
                    if !thought.is_empty() {
                        return Some(ExternalEngineEvent::ThinkingDelta { delta: thought });
                    }
                }
                if let Some(delta) = update.text_delta {
                    if !delta.is_empty() {
                        return Some(ExternalEngineEvent::ContentDelta { delta });
                    }
                }
            }
            None
        }
        "result" => {
            let res = parsed.result?;
            let usage = res.usage.map(|u| TokenUsage {
                input_tokens: u.input_tokens.unwrap_or(0),
                output_tokens: u.output_tokens.unwrap_or(0),
                reasoning_tokens: u.thinking_tokens.unwrap_or(0),
                cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
                cache_write_tokens: u.cache_write_tokens.unwrap_or(0),
            });
            Some(ExternalEngineEvent::Result {
                response: res.response.unwrap_or_default(),
                status: res.status.unwrap_or_else(|| "SUCCESS".to_string()),
                usage,
            })
        }
        _ => None,
    }
}

/// Execute a turn using an external engine CLI (`agy` or `claude`).
pub fn dispatch_external_turn(
    state: AppState,
    session_id: SessionId,
    session_record: &SessionRecord,
    workspace_root: &Path,
    user_prompt: &str,
    model: Option<&str>,
    engine: ExternalEngineKind,
) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    let session_record = session_record.clone();
    let workspace_root = workspace_root.to_path_buf();
    let user_prompt = user_prompt.to_string();
    let model = model.map(str::to_string);
    Box::pin(async move {
        let model = model.as_deref();
        let workspace_root = workspace_root.as_path();
        let user_prompt = user_prompt.as_str();
    let cancel_token = CancellationToken::new();
    {
        let mut map = state
            .active_cancellations
            .write()
            .expect("cancellation map lock poisoned");
        map.insert(session_id, cancel_token.clone());
    }

    let (steer_tx, mut steer_rx) = tokio::sync::mpsc::unbounded_channel::<SteerInput>();
    {
        let skills = SkillRegistry::discover(workspace_root);
        let mut map = state
            .active_steers
            .write()
            .expect("steer map lock poisoned");
        map.insert(
            session_id,
            crate::routes::ActiveSteerSession {
                sender: steer_tx,
                skills,
            },
        );
    }

    // 1. Mark session Running
    let _ = state
        .db
        .update_session_status(&session_id, SessionStatus::Running);
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Running,
    });

    let message_id = MessageId::new();
    let start_time = Instant::now();

    // 2. Prepare command
    let bin = match engine {
        ExternalEngineKind::Antigravity => crate::antigravity_discovery::find_agy_binary()
            .unwrap_or_else(|| std::path::PathBuf::from("agy")),
        ExternalEngineKind::ClaudeCode => find_claude_binary()
            .unwrap_or_else(|| std::path::PathBuf::from("claude")),
    };
    let mut cmd = tokio::process::Command::new(bin);
    cmd.current_dir(workspace_root);

    // Check if this session is linked to an existing external conversation
    let existing_conv_id = session_record
        .opencode_session_id
        .as_deref()
        .and_then(|id| id.strip_prefix(engine.prefix()))
        .or_else(|| {
            // Also allow matching if session title is a valid UUID
            session_record
                .title
                .as_deref()
                .filter(|t| uuid::Uuid::parse_str(t).is_ok())
        });

    if let Some(conv_id) = existing_conv_id {
        match engine {
            ExternalEngineKind::Antigravity => {
                cmd.arg("--conversation").arg(conv_id);
            }
            ExternalEngineKind::ClaudeCode => {
                cmd.arg("--resume").arg(conv_id);
            }
        }
    }

    let effective_prompt = if existing_conv_id.is_none() {
        if let Ok(history) = state.db.list_messages(&session_id) {
            let prior: Vec<_> = history
                .into_iter()
                .filter(|m| m.content.trim() != user_prompt.trim())
                .collect();
            if !prior.is_empty() {
                let mut preamble = String::from(
                    "[System note: The user switched to your model midway through an ongoing session. Below is the prior conversation history from this session for your context.]\n\n",
                );
                for m in prior {
                    let role = match m.role {
                        mahcode_core::Role::User => "User",
                        mahcode_core::Role::Assistant => "Assistant",
                        mahcode_core::Role::System => "System",
                        mahcode_core::Role::Tool => "Tool",
                    };
                    let text = m.content.trim();
                    if !text.is_empty() {
                        preamble.push_str(&format!("{role}: {text}\n\n"));
                    }
                }
                preamble.push_str(&format!(
                    "[End of prior conversation history. Respond to the user's latest message below.]\n\nUser: {user_prompt}"
                ));
                preamble
            } else {
                user_prompt.to_string()
            }
        } else {
            user_prompt.to_string()
        }
    } else {
        user_prompt.to_string()
    };

    cmd.arg("-p").arg(effective_prompt);
    cmd.arg("--output-format").arg("stream-json");
    cmd.arg("--dangerously-skip-permissions");

    if let Some(m) = model {
        let stripped = match engine {
            ExternalEngineKind::Antigravity => {
                m.strip_prefix("antigravity/").or_else(|| m.strip_prefix("agy/")).unwrap_or(m)
            }
            ExternalEngineKind::ClaudeCode => {
                m.strip_prefix("claude-code/").or_else(|| m.strip_prefix("claude-cli/")).unwrap_or(m)
            }
        };
        if stripped != "default" && !stripped.is_empty() {
            if let Some((model_name, effort)) = stripped.split_once(':').or_else(|| stripped.split_once('#')) {
                cmd.arg("--model").arg(format!("{model_name}-{effort}"));
            } else {
                cmd.arg("--model").arg(stripped);
            }
        }
    }

    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    // 3. Spawn child process
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let bin_name = engine.binary_name();
            tracing::error!(%session_id, error = %err, binary = %bin_name, "failed to spawn external engine");
            let _ = state
                .db
                .finish_session_run(&session_id, SessionStatus::Faulted, "spawn_failed");
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Faulted,
            });
            crate::dispatch::publish_error(
                &state.event_bus,
                session_id,
                format!("failed to start external agent '{bin_name}': {err}. Make sure '{bin_name}' is installed in your PATH."),
            );
            clean_up_active_controls(&state, session_id);
            return;
        }
    };

    let stdout = child.stdout.take();
    let mut reader = stdout.map(|s| BufReader::new(s).lines());

    let mut accumulated_content = String::new();
    let mut accumulated_thinking = String::new();
    let mut recorded_tool_calls: Vec<ToolCall> = Vec::new();
    let mut recorded_usage: Option<TokenUsage> = None;
    let mut turn_succeeded = false;

    // 4. Stream loop with cancellation check and live steer support
    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => {
                tracing::info!(%session_id, "external engine turn cancelled by user");
                let _ = child.kill().await;
                if !accumulated_content.is_empty() || !recorded_tool_calls.is_empty() {
                    let mut assistant = Message::assistant(session_id, &accumulated_content);
                    assistant.id = message_id;
                    if !accumulated_thinking.is_empty() {
                        assistant.thinking = Some(accumulated_thinking);
                    }
                    assistant.tool_calls = recorded_tool_calls;
                    assistant.token_usage = recorded_usage;
                    let _ = state.db.insert_message(&assistant);
                }
                let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                    session_id,
                    duration_ms: start_time.elapsed().as_millis() as u64,
                });
                let _ = state.db.finish_session_run(&session_id, SessionStatus::Idle, "cancelled");
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id,
                    status: SessionStatus::Idle,
                });
                clean_up_active_controls(&state, session_id);
                return;
            }
            Some(steer) = steer_rx.recv() => {
                tracing::info!(%session_id, "external engine turn received steer; interrupting active process to apply new instruction");
                let (persisted_tx, persisted_rx) = tokio::sync::oneshot::channel();
                let _ = steer.persistence_request.send(persisted_tx);
                let persisted = persisted_rx.await.unwrap_or(false);
                let _ = steer.acknowledgment.send(persisted);

                let _ = child.kill().await;
                if !accumulated_content.is_empty() || !recorded_tool_calls.is_empty() {
                    let mut assistant = Message::assistant(session_id, &accumulated_content);
                    assistant.id = message_id;
                    if !accumulated_thinking.is_empty() {
                        assistant.thinking = Some(accumulated_thinking);
                    }
                    assistant.tool_calls = recorded_tool_calls;
                    assistant.token_usage = recorded_usage;
                    let _ = state.db.insert_message(&assistant);
                }
                let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                    session_id,
                    duration_ms: start_time.elapsed().as_millis() as u64,
                });
                let _ = state.db.finish_session_run(&session_id, SessionStatus::Idle, "steered");
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id,
                    status: SessionStatus::Idle,
                });
                clean_up_active_controls(&state, session_id);

                if persisted {
                    let state_clone = state.clone();
                    let model_clone = model.map(str::to_string);
                    let steer_id = steer.id;
                    tokio::spawn(async move {
                        Box::pin(crate::dispatch::dispatch_turn_with_message_id(
                            state_clone,
                            session_id,
                            steer.content,
                            model_clone,
                            Some(steer_id),
                            None,
                        ))
                        .await;
                    });
                }
                return;
            }
            line_res = async {
                if let Some(r) = &mut reader {
                    r.next_line().await
                } else {
                    Ok(None)
                }
            } => {
                match line_res {
                    Ok(Some(line)) => {
                        if let Some(event) = parse_external_stream_line(&line) {
                            match event {
                                ExternalEngineEvent::Init { conversation_id } => {
                                    if let Some(ref cid) = conversation_id {
                                        let _ = state
                                            .db
                                             .update_session_opencode_id(&session_id, &format!("{}{cid}", engine.prefix()));
                                    }
                                }
                                ExternalEngineEvent::ToolStarted { step_index, tool_name, parameters } => {
                                    let tool_call_id = format!("{}-{step_index}", engine.binary_name());
                                    recorded_tool_calls.push(ToolCall {
                                        id: tool_call_id.clone(),
                                        name: tool_name.clone(),
                                        arguments: parameters.clone(),
                                    });
                                    let record = ToolCallRecord {
                                        id: tool_call_id.clone(),
                                        session_id,
                                        message_id: Some(message_id),
                                        tool_name: tool_name.clone(),
                                        arguments: parameters.clone(),
                                        result: None,
                                        is_error: false,
                                        duration_ms: None,
                                        created_at: Utc::now(),
                                    };
                                    let _ = state.db.insert_tool_call(&record);
                                    let _ = state.event_bus.publish(SystemEvent::ToolStarted {
                                        session_id,
                                        message_id,
                                        call_id: tool_call_id,
                                        tool_name,
                                        arguments: Some(parameters),
                                    });
                                }
                                ExternalEngineEvent::ToolCompleted { step_index, tool_name, output, duration_seconds } => {
                                    let tool_call_id = format!("{}-{step_index}", engine.binary_name());
                                    let args = recorded_tool_calls
                                        .iter()
                                        .find(|t| t.id == tool_call_id)
                                        .map(|t| t.arguments.clone())
                                        .unwrap_or(serde_json::Value::Null);
                                    let record = ToolCallRecord {
                                        id: tool_call_id.clone(),
                                        session_id,
                                        message_id: Some(message_id),
                                        tool_name: tool_name.clone(),
                                        arguments: args,
                                        result: Some(output.clone()),
                                        is_error: false,
                                        duration_ms: duration_seconds.map(|s| (s * 1000.0) as u64),
                                        created_at: Utc::now(),
                                    };
                                    let _ = state.db.insert_tool_call(&record);
                                    let _ = state.event_bus.publish(SystemEvent::ToolCompleted {
                                        session_id,
                                        message_id,
                                        call_id: tool_call_id,
                                        is_error: false,
                                        output: Some(output),
                                    });
                                }
                                ExternalEngineEvent::ThinkingDelta { delta } => {
                                    accumulated_thinking.push_str(&delta);
                                    let _ = state.event_bus.publish(SystemEvent::ThinkingDelta {
                                        session_id,
                                        message_id,
                                        delta,
                                    });
                                }
                                ExternalEngineEvent::ContentDelta { delta } => {
                                    accumulated_content.push_str(&delta);
                                    let _ = state.event_bus.publish(SystemEvent::TokenDelta {
                                        session_id,
                                        message_id,
                                        delta,
                                    });
                                }
                                ExternalEngineEvent::Result { response, status, usage } => {
                                    if !response.is_empty() && accumulated_content.is_empty() {
                                        accumulated_content = response;
                                    }
                                    if let Some(u) = usage {
                                        recorded_usage = Some(u);
                                    }
                                    if status == "SUCCESS" {
                                        turn_succeeded = true;
                                    }
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        // EOF reached
                        break;
                    }
                    Err(err) => {
                        tracing::warn!(%session_id, error = %err, "read error from external engine stdout");
                        break;
                    }
                }
            }
        }
    }

    let _ = child.wait().await;

    // 5. Persist assistant turn if content was received
    if !accumulated_content.is_empty() || !recorded_tool_calls.is_empty() {
        let mut assistant = Message::assistant(session_id, &accumulated_content);
        assistant.id = message_id;
        if !accumulated_thinking.is_empty() {
            assistant.thinking = Some(accumulated_thinking);
        }
        assistant.tool_calls = recorded_tool_calls;
        assistant.token_usage = recorded_usage;
        let _ = state.db.insert_message(&assistant);
    }

    // 6. Complete the turn
    let outcome = if turn_succeeded || !accumulated_content.is_empty() {
        "completed"
    } else {
        "failed"
    };

    let status = if outcome == "completed" {
        SessionStatus::Idle
    } else {
        SessionStatus::Faulted
    };

    let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
        session_id,
        duration_ms: start_time.elapsed().as_millis() as u64,
    });
    let _ = state.db.finish_session_run(&session_id, status, outcome);
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status,
    });

    tracing::info!(
        %session_id,
        duration_ms = start_time.elapsed().as_millis(),
        outcome,
        "external engine turn finished"
    );

    clean_up_active_controls(&state, session_id);
    })
}

fn clean_up_active_controls(state: &AppState, session_id: SessionId) {
    if let Ok(mut map) = state.active_cancellations.write() {
        map.remove(&session_id);
    }
    if let Ok(mut map) = state.active_steers.write() {
        map.remove(&session_id);
    }
}

#[cfg(test)]
#[path = "dispatch_external_tests.rs"]
mod dispatch_external_tests;
