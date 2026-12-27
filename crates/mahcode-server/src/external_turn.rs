//! Per-turn state for external engine dispatch: command construction,
//! the streaming assistant-message accumulator, and event translation.

use std::path::Path;
use std::time::Instant;

use chrono::Utc;
use mahcode_core::{Message, MessageId, SessionId, SystemEvent, TokenUsage, ToolCall};

use crate::AppState;
use crate::db::ToolCallRecord;
use crate::dispatch_external::ExternalEngineKind;
use crate::engine_prompt::{
    BotPromptContext, bot_instructions_catch_up_note, bot_instructions_hash,
    bot_telegram_catch_up_note, bot_telegram_state,
    engine_identity_note_with_bot, model_change_note, model_display_label,
};
use crate::external_stream::{ExternalChild, engine_call_id};

/// Build the engine command for a long-lived stream-json print session.
/// The prompt itself is written to stdin, never passed on argv.
///
/// `model_label` is the human-readable model name for identity notes (see
/// [`model_display_label`]). Claude Code gets the mahcode identity note as a
/// launch flag on EVERY launch — a flag is never written into Claude's own
/// history, so the note is always current even across model switches.
/// Antigravity has no such flag; its note travels inside the first message
/// instead (see `first_message_with_note` in `dispatch_external.rs`).
#[allow(clippy::too_many_arguments)]
pub fn build_command(
    engine: ExternalEngineKind,
    bin: &Path,
    workspace_root: &Path,
    conversation_id: Option<&str>,
    model: Option<&str>,
    session_id: SessionId,
    model_label: Option<&str>,
    memory_enabled: bool,
) -> tokio::process::Command {
    build_command_with_permissions(
        engine,
        bin,
        workspace_root,
        conversation_id,
        model,
        session_id,
        model_label,
        memory_enabled,
        mahcode_core::PermissionMode::FullAccess,
        None,
    )
}

/// Build the engine command with explicit permission mode and optional `--mcp-config`.
#[allow(clippy::too_many_arguments)]
pub fn build_command_with_permissions(
    engine: ExternalEngineKind,
    bin: &Path,
    workspace_root: &Path,
    conversation_id: Option<&str>,
    model: Option<&str>,
    session_id: SessionId,
    model_label: Option<&str>,
    memory_enabled: bool,
    permission_mode: mahcode_core::PermissionMode,
    mcp_config_path: Option<&Path>,
) -> tokio::process::Command {
    build_command_with_permissions_and_bot(
        engine,
        bin,
        workspace_root,
        conversation_id,
        model,
        session_id,
        model_label,
        memory_enabled,
        permission_mode,
        mcp_config_path,
        None,
        None,
    )
}

/// Build the engine command with explicit permission mode, optional
/// `--mcp-config`, and optional Project Bot prompt context.
#[allow(clippy::too_many_arguments)]
pub fn build_command_with_permissions_and_bot(
    engine: ExternalEngineKind,
    bin: &Path,
    workspace_root: &Path,
    conversation_id: Option<&str>,
    model: Option<&str>,
    session_id: SessionId,
    model_label: Option<&str>,
    memory_enabled: bool,
    permission_mode: mahcode_core::PermissionMode,
    mcp_config_path: Option<&Path>,
    bot: Option<&BotPromptContext>,
    // A restricted session's flags, replacing the permission-mode ones.
    restricted: Option<&[String]>,
) -> tokio::process::Command {
    let mut cmd = crate::cli_command::command_for(bin);
    cmd.current_dir(workspace_root);
    // `mahcode mcp serve`, started by the CLI, names the calling bot with this.
    // Removed for others so an outer bot's id is never inherited.
    match bot.map(|_| ()).or(restricted.map(|_| ())) {
        Some(()) => cmd.env(mahcode_core::env_scrub::CALLER_SESSION_ENV, session_id.to_string()),
        None => cmd.env_remove(mahcode_core::env_scrub::CALLER_SESSION_ENV),
    };
    if engine == ExternalEngineKind::Codex {
        codex_args(&mut cmd, conversation_id, model, permission_mode, restricted);
        return finish_command(cmd);
    }
    if let Some(conv_id) = conversation_id {
        match engine {
            ExternalEngineKind::Antigravity => cmd.arg("--conversation").arg(conv_id),
            ExternalEngineKind::ClaudeCode => cmd.arg("--resume").arg(conv_id),
            ExternalEngineKind::Codex => unreachable!("codex builds its own argv"),
        };
    }
    cmd.arg("--input-format").arg("stream-json");
    cmd.arg("--output-format").arg("stream-json");
    match restricted {
        Some(args) => cmd.args(args),
        None => cmd.args(crate::external_permissions::permission_args(
            engine,
            permission_mode,
            mcp_config_path,
        )),
    };
    if restricted.is_some() && engine == ExternalEngineKind::ClaudeCode {
        cmd.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
    }
    cmd.args(engine_model_args(engine, model));
    match engine {
        // `agy -p` consumes the next argv token as its prompt; `-p=` selects
        // print mode with prompts read from stdin.
        ExternalEngineKind::Antigravity => {
            cmd.arg("-p=");
        }
        // Partial messages give live text; --verbose is required for
        // stream-json output in print mode.
        ExternalEngineKind::ClaudeCode => {
            let note = engine_identity_note_with_bot(
                engine,
                session_id,
                model_label,
                memory_enabled,
                bot,
            );
            cmd.arg("-p").arg("--verbose").arg("--include-partial-messages").arg("--append-system-prompt").arg(note);
        }
        ExternalEngineKind::Codex => unreachable!("codex builds its own argv"),
    };
    finish_command(cmd)
}

/// `codex exec [resume <thread>] --json … -`: one process per prompt, read
/// from stdin until EOF. `resume` takes no `--cd`; the process cwd is the
/// workspace root. Codex has no launch flag for the mahcode identity note, so
/// like Antigravity it travels in the first message of a new conversation.
fn codex_args(
    cmd: &mut tokio::process::Command,
    conversation_id: Option<&str>,
    model: Option<&str>,
    permission_mode: mahcode_core::PermissionMode,
    restricted: Option<&[String]>,
) {
    cmd.arg("exec");
    if let Some(conv_id) = conversation_id {
        cmd.arg("resume").arg(conv_id);
    }
    cmd.arg("--json").arg("--skip-git-repo-check");
    match restricted {
        Some(args) => cmd.args(args),
        None => cmd.args(crate::external_permissions::permission_args(
            ExternalEngineKind::Codex,
            permission_mode,
            None,
        )),
    };
    cmd.args(engine_model_args(ExternalEngineKind::Codex, model));
    cmd.arg("-");
}

fn finish_command(mut cmd: tokio::process::Command) -> tokio::process::Command {
    cmd.stdin(std::process::Stdio::piped());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    cmd.kill_on_drop(true);
    cmd
}

/// Human-readable model label for an engine's identity note: catalog display
/// name + id, e.g. `Opus (claude-code/opus)`; the bare id with any effort
/// suffix stripped when the catalog has no display name.
pub fn engine_model_label(state: &AppState, model: Option<&str>) -> Option<String> {
    model.map(|m| model_display_label(state, m))
}

/// Whether the mahcode identity note travels in the first stdin message of a
/// new conversation. Antigravity and Codex: Claude Code gets it as a launch flag.
pub(crate) fn identity_note_in_stdin(engine: ExternalEngineKind) -> bool {
    matches!(engine, ExternalEngineKind::Antigravity | ExternalEngineKind::Codex)
}

/// Whether a resumed conversation needs a model-change marker: Antigravity
/// and Codex (Claude's launch flag already names the current model), and only when
/// a model was stored and differs from the requested one, ignoring any effort
/// suffix and case.
pub(crate) fn needs_model_change_marker(engine: ExternalEngineKind, requested: &str, stored: Option<&str>) -> bool {
    let Some(stored) = stored else { return false };
    let base = |m: &str| crate::routes::strip_model_effort_suffix(m).to_ascii_lowercase();
    identity_note_in_stdin(engine) && base(requested) != base(stored)
}

/// The model-change marker to prefix the first stdin message of a RESUMED
/// turn with, if any (see [`needs_model_change_marker`]).
pub(crate) fn resume_model_catch_up(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    model: Option<&str>,
) -> Option<String> {
    let model = model?;
    let stored = state
        .db
        .engine_binding(&session_id, engine.key())
        .ok()
        .flatten()
        .and_then(|b| b.model);
    needs_model_change_marker(engine, model, stored.as_deref())
        .then(|| model_change_note(&model_display_label(state, model)))
}

/// `app_preferences` key recording what a stdin-note external engine was last
/// told about its bot in `session_id`: `<instructions hash>:<telegram state>`.
/// Values stored before Telegram was covered are the hash alone.
pub(crate) fn bot_prompt_hash_key(session_id: SessionId, engine: ExternalEngineKind) -> String {
    format!("bot_prompt_hash:{session_id}:{}", engine.key())
}

/// One-time catch-up notes to prepend to a RESUMED stdin-note turn when the
/// bot's name, instructions or Telegram switches have changed since the last
/// synced turn.
pub(crate) fn resume_bot_catch_up(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    bot: Option<&BotPromptContext>,
) -> Option<String> {
    if !identity_note_in_stdin(engine) {
        return None;
    }
    let bot = bot?;
    let stored = state
        .db
        .get_preference(&bot_prompt_hash_key(session_id, engine))
        .ok()
        .flatten();
    let (hash, telegram) = match stored.as_deref() {
        Some(value) => {
            let (hash, telegram) = value.split_once(':').unwrap_or((value, "off"));
            (Some(hash), telegram)
        }
        None => (None, "off"),
    };
    let mut notes = Vec::new();
    let never_had_any = hash.is_none() && bot.instructions.trim().is_empty();
    if !never_had_any && hash != Some(bot_instructions_hash(bot).as_str()) {
        notes.push(bot_instructions_catch_up_note(bot));
    }
    if telegram != bot_telegram_state(bot) {
        notes.push(bot_telegram_catch_up_note(bot));
    }
    (!notes.is_empty()).then(|| notes.join("\n"))
}

/// Best-effort sync point after a turn for a stdin-note external engine:
/// persist what it was told so subsequent resumed turns only emit a catch-up
/// note when that changes.
pub(crate) fn sync_bot_prompt_hash(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    bot: Option<&BotPromptContext>,
) {
    if !identity_note_in_stdin(engine) {
        return;
    }
    let Some(bot) = bot else { return };
    let key = bot_prompt_hash_key(session_id, engine);
    let value = format!("{}:{}", bot_instructions_hash(bot), bot_telegram_state(bot));
    if let Err(error) = state.db.set_preference(&key, &value) {
        tracing::warn!(%session_id, engine = engine.key(), error = %error, "failed to store bot prompt hash");
    }
}

/// Best-effort sync point after an external turn: record that the engine's
/// context was established under `model`. Called at the end of every turn
/// that produced a result; errors are swallowed because a
/// missed stamp only costs one redundant catch-up marker next turn.
pub(crate) fn sync_external_identity(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    model: Option<&str>,
) {
    if let Some(model) = model
        && let Err(error) = state.db.establish_engine_identity(&session_id, engine.key(), model)
    {
        tracing::warn!(%session_id, %model, engine = engine.key(), error = %error, "failed to stamp external engine identity");
    }
}

/// Engine model flags. The provider prefix is stripped and a `:effort` /
/// `#effort` suffix becomes `agy --model name-effort`,
/// `claude --model name --effort effort` or
/// `codex -m name -c model_reasoning_effort="effort"`; `default` keeps the
/// CLI's own model.
pub fn engine_model_args(engine: ExternalEngineKind, model: Option<&str>) -> Vec<String> {
    let Some(m) = model else { return Vec::new() };
    let stripped = match engine {
        ExternalEngineKind::Antigravity => m.strip_prefix("antigravity/").or_else(|| m.strip_prefix("agy/")).unwrap_or(m),
        ExternalEngineKind::ClaudeCode => m.strip_prefix("claude-code/").or_else(|| m.strip_prefix("claude-cli/")).unwrap_or(m),
        ExternalEngineKind::Codex => m.strip_prefix("codex/").or_else(|| m.strip_prefix("codex-cli/")).unwrap_or(m),
    };
    let (name, effort) = match stripped.split_once(':').or_else(|| stripped.split_once('#')) {
        Some((name, effort)) => (name, Some(effort)),
        None => (stripped, None),
    };
    let mut args = Vec::new();
    match engine {
        ExternalEngineKind::Antigravity => {
            if !name.is_empty() && name != "default" {
                // `agy` model ids end in the effort; an explicit one replaces it.
                let value = effort.filter(|e| !e.is_empty()).map_or_else(
                    || name.to_string(),
                    |e| {
                        let base = ["-low", "-medium", "-high"]
                            .iter()
                            .find_map(|level| name.strip_suffix(level))
                            .unwrap_or(name);
                        format!("{base}-{e}")
                    },
                );
                args.extend(["--model".to_string(), value]);
            }
        }
        ExternalEngineKind::ClaudeCode => {
            if !name.is_empty() && name != "default" {
                args.extend(["--model".to_string(), name.to_string()]);
            }
            if let Some(effort) = effort.filter(|e| !e.is_empty()) {
                args.extend(["--effort".to_string(), effort.to_string()]);
            }
        }
        ExternalEngineKind::Codex => {
            if !name.is_empty() && name != "default" {
                args.extend(["-m".to_string(), name.to_string()]);
            }
            if let Some(effort) = effort.filter(|e| !e.is_empty()) {
                args.extend(["-c".to_string(), format!("model_reasoning_effort=\"{effort}\"")]);
            }
        }
    }
    args
}

/// Tool-card arguments for a subagent launch step.
pub fn subagent_arguments(children: &[ExternalChild]) -> serde_json::Value {
    let first = children.first().cloned().unwrap_or_default();
    serde_json::json!({
        "Role": first.role,
        "TypeName": first.type_name,
        "Prompt": first.prompt,
        "subagents": children.iter().map(|c| serde_json::json!({
            "role": c.role,
            "type_name": c.type_name,
            "prompt": c.prompt,
        })).collect::<Vec<_>>(),
    })
}

/// Tool result for a launched subagent. Shaped like a native background
/// spawn so every client links the card to the child session.
pub fn subagent_output(children: &[ExternalChild]) -> String {
    let first = children.iter().find_map(|c| c.conversation_id.clone());
    serde_json::json!({
        "status": "spawned",
        "mode": "background",
        "child_session_id": first,
        "conversationId": first,
        "children": children.iter().map(|c| serde_json::json!({
            "conversation_id": c.conversation_id,
            "role": c.role,
        })).collect::<Vec<_>>(),
    })
    .to_string()
}

/// One assistant message being streamed from the engine.
pub struct TurnAccum {
    pub message_id: MessageId,
    /// The assistant row exists in SQLite (written on the first tool event).
    persisted: bool,
    pub content: String,
    pub thinking: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<TokenUsage>,
    /// Timestamp when this assistant message first began streaming or started a
    /// tool call, so a steer persisted before `Result` still sorts after it.
    pub created_at: Option<chrono::DateTime<Utc>>,
}

impl Default for TurnAccum {
    fn default() -> Self {
        Self {
            message_id: MessageId::new(),
            persisted: false,
            content: String::new(),
            thinking: String::new(),
            tool_calls: Vec::new(),
            usage: None,
            created_at: None,
        }
    }
}

impl TurnAccum {
    pub fn is_empty(&self) -> bool {
        self.content.is_empty() && self.tool_calls.is_empty()
    }

    /// Record the start timestamp on the first streamed delta or tool call.
    pub fn mark_started(&mut self) {
        if self.created_at.is_none() {
            self.created_at = Some(Utc::now());
        }
    }

    /// Ensure an already-started assistant message sorts strictly before `ts`
    /// (for a steer persisted in the same microsecond before `flush` runs).
    /// Compares at the database's microsecond precision: two times within one
    /// microsecond tie once stored, and the earlier-inserted row would win.
    pub fn clamp_started_before(&mut self, ts: chrono::DateTime<Utc>) {
        if let Some(started) = self.created_at
            && started.timestamp_micros() >= ts.timestamp_micros()
        {
            self.created_at = Some(ts - chrono::Duration::microseconds(1));
        }
    }

    fn message(&self, session_id: SessionId) -> Message {
        let mut assistant = Message::assistant(session_id, &self.content);
        assistant.id = self.message_id;
        if let Some(created_at) = self.created_at {
            assistant.created_at = created_at;
        }
        if !self.thinking.is_empty() {
            assistant.thinking = Some(self.thinking.clone());
        }
        assistant.tool_calls = self.tool_calls.clone();
        assistant.token_usage = self.usage;
        assistant
    }

    /// Write the assistant row now so tool calls (and running subagent
    /// cards) survive a reload or session switch mid-turn.
    fn ensure_row(&mut self, state: &AppState, session_id: SessionId) {
        if !self.persisted {
            self.persisted = state.db.upsert_message_body(&self.message(session_id)).is_ok();
        }
    }

    /// Text or thinking after tool calls starts a new step message, so
    /// history replays in execution order (text, tools, text, ...).
    pub fn split_after_tools(&mut self, state: &AppState, session_id: SessionId, delta: &str) {
        if !self.tool_calls.is_empty() && !delta.trim().is_empty() {
            self.flush(state, session_id);
        }
    }

    /// Persist the assistant message (if any) and start a fresh one.
    pub fn flush(&mut self, state: &AppState, session_id: SessionId) {
        let done = std::mem::take(self);
        if done.is_empty() && !done.persisted {
            return;
        }
        let _ = state.db.upsert_message_body(&done.message(session_id));
    }

    /// Record and publish a started tool step.
    pub fn tool_started(&mut self, state: &AppState, session_id: SessionId, call_id: String, tool_name: String, arguments: serde_json::Value) {
        self.mark_started();
        if let Some(existing) = self.tool_calls.iter_mut().find(|t| t.id == call_id) {
            if is_fuller_args(&arguments, &existing.arguments) {
                existing.arguments = arguments.clone();
            }
        } else {
            self.tool_calls.push(ToolCall { id: call_id.clone(), name: tool_name.clone(), arguments: arguments.clone() });
        }
        self.ensure_row(state, session_id);
        self.store_call(state, session_id, &call_id, &tool_name, arguments.clone(), None, false, None);
        let _ = state.event_bus.publish(SystemEvent::ToolStarted {
            session_id,
            message_id: self.message_id,
            call_id,
            tool_name,
            arguments: Some(arguments),
        });
    }

    /// Upgrade a tool call's stored arguments if `parameters` carries more
    /// fields/content than what arrived at `ToolStarted` (e.g. Antigravity
    /// progressive parameter streaming). Publishes a `ToolStarted` update so
    /// live UI clients immediately render the full diff before completion.
    pub fn update_tool_args(&mut self, state: &AppState, session_id: SessionId, call_id: &str, tool_name: &str, parameters: serde_json::Value) {
        let Some(existing) = self.tool_calls.iter_mut().find(|t| t.id == call_id) else {
            return;
        };
        if !is_fuller_args(&parameters, &existing.arguments) {
            return;
        }
        existing.arguments = parameters.clone();
        let _ = state.event_bus.publish(SystemEvent::ToolStarted {
            session_id,
            message_id: self.message_id,
            call_id: call_id.to_string(),
            tool_name: tool_name.to_string(),
            arguments: Some(parameters),
        });
    }

    /// Record and publish a finished (or failed) tool step.
    #[allow(clippy::too_many_arguments)]
    pub fn tool_finished(&mut self, state: &AppState, session_id: SessionId, call_id: String, tool_name: String, output: String, is_error: bool, duration_seconds: Option<f64>) {
        let args = self
            .tool_calls
            .iter()
            .find(|t| t.id == call_id)
            .map(|t| t.arguments.clone())
            .unwrap_or(serde_json::Value::Null);
        let duration_ms = duration_seconds.map(|s| (s * 1000.0) as u64);
        self.ensure_row(state, session_id);
        self.store_call(state, session_id, &call_id, &tool_name, args, Some(output.clone()), is_error, duration_ms);
        let _ = state.event_bus.publish(SystemEvent::ToolCompleted {
            session_id,
            message_id: self.message_id,
            call_id,
            is_error,
            output: Some(output),
            images: Vec::new(),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn store_call(&self, state: &AppState, session_id: SessionId, call_id: &str, tool_name: &str, arguments: serde_json::Value, result: Option<String>, is_error: bool, duration_ms: Option<u64>) {
        let record = ToolCallRecord {
            id: call_id.to_string(),
            session_id,
            message_id: Some(self.message_id),
            tool_name: tool_name.to_string(),
            arguments,
            result,
            is_error,
            duration_ms,
            created_at: Utc::now(),
        };
        let _ = state.db.insert_tool_call(&record);
    }
}

/// Call id for `step_index` in the engine conversation (falls back to the
/// mahcode session id before the engine reported its conversation id).
pub fn call_id(engine: ExternalEngineKind, conversation_id: Option<&str>, session_id: SessionId, step_index: usize) -> String {
    let fallback = session_id.to_string();
    engine_call_id(engine, conversation_id.unwrap_or(&fallback), step_index)
}

/// True when `candidate` carries more tool-call arguments than `current`
/// (more object keys, or same key count with longer serialized content).
pub fn is_fuller_args(candidate: &serde_json::Value, current: &serde_json::Value) -> bool {
    match (candidate.as_object(), current.as_object()) {
        (Some(cand), Some(curr)) => {
            cand.len() > curr.len()
                || (cand.len() == curr.len() && candidate.to_string().len() > current.to_string().len())
        }
        (Some(cand), None) => !cand.is_empty(),
        _ => current.is_null() && !candidate.is_null(),
    }
}

/// Turn duration in milliseconds for `TurnCompleted`.
pub fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}
