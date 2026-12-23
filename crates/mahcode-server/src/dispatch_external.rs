//! External autonomous engine dispatcher for `mahcode-server`.
//!
//! Handles sessions whose agent engine lives outside mahcode's runner loop
//! (Antigravity `agy`, Claude Code `claude`, Codex `codex`). The engine CLI
//! runs in stream-json print mode anchored to the session's workspace root
//! (Codex: one `codex exec --json` process per prompt, resumed by thread id):
//! - prompts and steering messages are NDJSON lines on stdin
//!   ([`crate::external_stream`]),
//! - stdout NDJSON is translated to native [`SystemEvent`]s (thinking,
//!   content, tool cards) and persisted per assistant message
//!   ([`crate::external_turn`]),
//! - engine-native subagents become real child sessions with live status and
//!   transcripts ([`crate::external_subagents`]).

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Instant;

use mahcode_agent::runner::{CancellationToken, SteerInput};
use mahcode_agent::SkillRegistry;
use mahcode_core::{ProcessEngine, ProcessHost, SessionId, SessionStatus, SystemEvent};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::AppState;
use crate::db::SessionRecord;
pub use crate::external_stream::{
    ExternalChild, ExternalEngineEvent, encode_interrupt_request, encode_user_message, engine_call_id, parse_engine_line,
    parse_external_stream_line,
};
use crate::external_events::TurnState;
use crate::external_turn::{build_command_with_permissions_and_bot, elapsed_ms};

use crate::antigravity_followup::spawn_followup_watcher;
use crate::engine_prompt::{BotPromptContext, bot_prompt_context, engine_identity_note_with_bot};

/// Supported external CLI autonomous engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalEngineKind {
    Antigravity,
    ClaudeCode,
    Codex,
}

impl ExternalEngineKind {
    pub fn binary_name(&self) -> &str {
        match self {
            Self::Antigravity => "agy",
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    /// Stable persistence key for this engine (never change these strings).
    pub fn key(&self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
        }
    }

    /// Human-readable engine name used in the mahcode identity note.
    pub fn display_name(&self) -> &str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Locate the CLI binary for this engine, if installed.
    pub fn find_binary(&self) -> Option<std::path::PathBuf> {
        match self {
            Self::Antigravity => crate::antigravity_discovery::find_agy_binary(),
            Self::ClaudeCode => find_claude_binary(),
            Self::Codex => crate::codex_discovery::find_codex_binary(),
        }
    }

    /// Returns `true` when the CLI binary for this engine is installed.
    pub fn is_installed(&self) -> bool {
        #[cfg(test)]
        if crate::engine_test_support::assumed_installed() {
            return true;
        }
        self.find_binary().is_some()
    }
}

/// Clear, user-facing error message when an external engine binary is missing.
pub(crate) fn missing_binary_error(engine: ExternalEngineKind) -> String {
    let bin = engine.binary_name();
    let display = engine.display_name();
    format!("{display} CLI ('{bin}') is not installed or not in PATH; install '{bin}' or select another model.")
}

/// Returns `true` when `id` names an external engine whose CLI binary is missing.
pub(crate) fn is_external_model_unavailable(id: &str) -> bool {
    detect_external_engine(Some(id), "", None).is_some_and(|e| !e.is_installed())
}

/// Returns `Err(ServerError::BadRequest)` with a clear message when `id` names
/// an external engine whose CLI binary is missing.
pub(crate) fn check_external_model_available(id: &str) -> Result<(), crate::ServerError> {
    if let Some(engine) = detect_external_engine(Some(id), "", None)
        && !engine.is_installed()
    {
        return Err(crate::ServerError::BadRequest(missing_binary_error(engine)));
    }
    Ok(())
}

/// Validate that an external engine can run the current turn (binary installed
/// and no profile tool allowlist that the external CLI cannot enforce).
pub(crate) fn validate_external_dispatch(
    engine: ExternalEngineKind,
    has_profile_tools: bool,
) -> Result<(), String> {
    if !engine.is_installed() {
        return Err(missing_binary_error(engine));
    }
    if has_profile_tools {
        let name = engine.display_name();
        return Err(format!(
            "{name} cannot enforce the agent profile's tool allowlist. Select a native mahcode model."
        ));
    }
    Ok(())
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
        if is_codex_model(&lower) {
            return Some(ExternalEngineKind::Codex);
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
        if is_codex_model(&lower) {
            return Some(ExternalEngineKind::Codex);
        }
    }

    let lower_agent = agent.to_ascii_lowercase();
    if lower_agent == "antigravity" || lower_agent == "agy" || lower_agent.starts_with("antigravity-") {
        return Some(ExternalEngineKind::Antigravity);
    }
    if lower_agent == "claude-code" || lower_agent == "claude-cli" || lower_agent.starts_with("claude-code-") {
        return Some(ExternalEngineKind::ClaudeCode);
    }
    if is_codex_agent(&lower_agent) {
        return Some(ExternalEngineKind::Codex);
    }

    None
}

/// `codex/<slug>` or `codex-cli/<slug>` (lowercased) routes to the Codex engine.
fn is_codex_model(lower: &str) -> bool {
    lower.starts_with("codex/") || lower.starts_with("codex-cli/")
}

fn is_codex_agent(lower: &str) -> bool {
    lower == "codex" || lower == "codex-cli" || lower.starts_with("codex-")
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
        || is_codex_agent(&lower)
}

/// Execute a turn using an external engine CLI (`agy`, `claude` or `codex`).
///
/// The engine runs as one print-mode process fed NDJSON prompts on stdin.
/// Steering messages are written to the same stdin instead of killing the
/// process, so engine-side background work (subagents, tasks) survives.
/// Stdin is closed once every prompt sent has produced its `result`.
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
        let Some(bin) = engine.find_binary() else {
            let error = missing_binary_error(engine);
            let _ = state.db.finish_session_run_with_error(
                &session_id,
                SessionStatus::Faulted,
                "missing_binary",
                Some(&error),
            );
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Faulted,
            });
            crate::dispatch::publish_error(&state.event_bus, session_id, error);
            clean_up_active_controls(&state, session_id);
            return;
        };
        run_external_turn(state, session_id, session_record, workspace_root, user_prompt, model, engine, bin).await;
    })
}

/// Look up the persisted engine binding for `(session_id, engine)`.
///
/// Reads `session_engine_bindings` directly; the legacy `record.title` UUID
/// fallback was removed because it leaked Antigravity conversation ids into
/// Codex/Claude resumes and the `session_engine_bindings` migration backfills
/// legacy rows.
fn existing_conversation(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
) -> Option<crate::db::EngineBinding> {
    state.db.engine_binding(&session_id, engine.key()).ok().flatten()
}

/// Compose the very first message written to a NEW engine conversation,
/// returning `(message, migration_context)` so callers can inspect any
/// carried-over transcript counts.
///
/// Antigravity has no launch flag to carry the mahcode identity note, so it
/// travels at the top of the first message, WITHOUT the model line (the
/// message is baked into AG's history and a model line would go stale).
/// Claude Code gets its note via `--append-system-prompt` instead, so its
/// stdin carries only the history preamble and the user's message.
pub(crate) struct FirstMessageResult {
    pub prompt: String,
    pub carried: usize,
    pub omitted: usize,
    pub has_prior_context: bool,
    pub method: crate::engine_bridge_summary::MigrationMethod,
    pub bridge_model: Option<String>,
    pub strategy: mahcode_core::MigrationStrategy,
}

pub(crate) async fn first_message_with_note(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    user_prompt: &str,
    is_migration: bool,
    strategy: mahcode_core::MigrationStrategy,
) -> FirstMessageResult {
    if strategy == mahcode_core::MigrationStrategy::Fresh {
        let memory_enabled =
            crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents;
        let bot_ctx = bot_prompt_context(state, session_id);
        let prompt = wrap_with_identity_note(
            engine,
            session_id,
            user_prompt,
            memory_enabled,
            bot_ctx.as_ref(),
        );
        let has_prior = is_migration && state.db.session_has_messages(&session_id).unwrap_or(false);
        return FirstMessageResult {
            prompt,
            carried: 0,
            omitted: 0,
            has_prior_context: has_prior,
            method: crate::engine_bridge_summary::MigrationMethod::Direct,
            bridge_model: None,
            strategy: mahcode_core::MigrationStrategy::Fresh,
        };
    }

    let (effective_strategy, summary_model_label) =
        if strategy == mahcode_core::MigrationStrategy::Summarize && is_migration {
            let session = state.db.get_session(&session_id).ok().flatten();
            if let Some(summary_model_id) =
                crate::engine_bridge_summary::resolve_bridge_model(state, session.as_ref())
            {
                match crate::dispatch_handoff::handoff_session(
                    state,
                    session_id,
                    Some(summary_model_id),
                    true,
                    true,
                )
                .await
                {
                    Ok(resp) => {
                        let _ = state
                            .db
                            .insert_message(&mahcode_core::Message::user(session_id, user_prompt));
                        let label = crate::engine_prompt::model_display_label(state, &resp.model);
                        (mahcode_core::MigrationStrategy::Summarize, Some(label))
                    }
                    Err(error) => {
                        tracing::warn!(
                            %session_id,
                            error = %error,
                            "migration handoff failed; falling back to as_is"
                        );
                        (mahcode_core::MigrationStrategy::AsIs, None)
                    }
                }
            } else {
                tracing::warn!(
                    %session_id,
                    "migration summarize skipped: no native summarizing model available; falling back to as_is"
                );
                (mahcode_core::MigrationStrategy::AsIs, None)
            }
        } else {
            (mahcode_core::MigrationStrategy::AsIs, None)
        };

    let migration = crate::engine_migration::portable_context(
        state,
        session_id,
        user_prompt,
        crate::engine_migration::MIGRATION_MAX_CHARS,
    );
    // `AsIs` means literally as is: never spend a provider call on the dropped
    // tail. Only the `Summarize` strategy may bridge-summarize what did not fit.
    let may_bridge = effective_strategy == mahcode_core::MigrationStrategy::Summarize;
    let (migration, method) = match migration {
        Some(ctx) if may_bridge => {
            let (ctx, method) =
                crate::engine_bridge_summary::bridge_if_truncated(state, session_id, ctx).await;
            (Some(ctx), method)
        }
        Some(ctx) => (Some(ctx), crate::engine_bridge_summary::MigrationMethod::Direct),
        None => (None, crate::engine_bridge_summary::MigrationMethod::Direct),
    };
    let body = match &migration {
        Some(ctx) => format!("{}\n\nUser: {user_prompt}", ctx.text),
        None => user_prompt.to_string(),
    };
    let memory_enabled =
        crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents;
    let bot_ctx = bot_prompt_context(state, session_id);
    let prompt = wrap_with_identity_note(
        engine,
        session_id,
        &body,
        memory_enabled,
        bot_ctx.as_ref(),
    );
    let (carried, omitted, has_prior_context, bridge_model) = match migration {
        Some(ctx) => (
            ctx.included,
            ctx.omitted,
            true,
            ctx.bridge_model.or(summary_model_label),
        ),
        None => (0, 0, false, summary_model_label),
    };
    FirstMessageResult {
        prompt,
        carried,
        omitted,
        has_prior_context,
        method,
        bridge_model,
        strategy: effective_strategy,
    }
}

fn wrap_with_identity_note(
    engine: ExternalEngineKind,
    session_id: SessionId,
    body: &str,
    memory_enabled: bool,
    bot: Option<&BotPromptContext>,
) -> String {
    if !crate::external_turn::identity_note_in_stdin(engine) {
        return body.to_string();
    }
    let mut composed = engine_identity_note_with_bot(
        engine,
        session_id,
        None,
        memory_enabled,
        bot,
    );
    composed.push_str("\n\n---\n\n");
    composed.push_str(body);
    composed
}

fn register_controls(state: &AppState, session_id: SessionId, workspace_root: &Path) -> (CancellationToken, tokio::sync::mpsc::UnboundedReceiver<SteerInput>) {
    let cancel_token = CancellationToken::new();
    state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .insert(session_id, cancel_token.clone());
    let (steer_tx, steer_rx) = tokio::sync::mpsc::unbounded_channel::<SteerInput>();
    let skills = SkillRegistry::discover(workspace_root);
    state
        .active_steers
        .write()
        .expect("steer map lock poisoned")
        .insert(session_id, crate::routes::ActiveSteerSession { sender: steer_tx, skills });
    (cancel_token, steer_rx)
}

fn set_status(state: &AppState, session_id: SessionId, status: SessionStatus, outcome: Option<&str>) {
    let _ = match outcome {
        Some(outcome) => state.db.finish_session_run(&session_id, status, outcome),
        None => state.db.update_session_status(&session_id, status),
    };
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged { session_id, status });
    if matches!(status, SessionStatus::Running | SessionStatus::Faulted) {
        crate::bot_quota_resume::spawn_check_for_session(state, session_id);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_external_turn(
    state: AppState,
    session_id: SessionId,
    session_record: SessionRecord,
    workspace_root: std::path::PathBuf,
    user_prompt: String,
    model: Option<String>,
    engine: ExternalEngineKind,
    bin: std::path::PathBuf,
) {
    let (cancel_token, mut steer_rx) = register_controls(&state, session_id, &workspace_root);
    set_status(&state, session_id, SessionStatus::Running, None);
    let start_time = Instant::now();

    let binding = existing_conversation(&state, session_id, engine);
    let conversation_id = binding.as_ref().map(|b| b.conversation_id.clone());
    let synced_at = binding.as_ref().and_then(|b| b.synced_at);
    let conversation_id_for_watcher = conversation_id.clone();
    let bot_ctx = bot_prompt_context(&state, session_id);
    let model_label = crate::external_turn::engine_model_label(&state, model.as_deref());
    // Decided BEFORE this turn stamps the model (compares to the previous one).
    let mut pending_checkpoint_id: Option<String> = None;
    let mut first_prompt = if conversation_id.is_none() {
        if let Some((cp_id, seed_block)) =
            crate::bot_compactor::build_external_checkpoint_seed(&state, session_id, &user_prompt)
        {
            pending_checkpoint_id = Some(cp_id);
            let memory_enabled =
                crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents;
            let body = format!("{seed_block}\n\n{user_prompt}");
            wrap_with_identity_note(
                engine,
                session_id,
                &body,
                memory_enabled,
                bot_ctx.as_ref(),
            )
        } else {
            let from_key = session_record.last_engine.as_deref();
            let is_migration = from_key.is_some_and(|from| from != engine.key());
            let strategy = session_record
                .migration_strategy
                .as_deref()
                .and_then(|s| s.parse::<mahcode_core::MigrationStrategy>().ok())
                .unwrap_or_default();
            let has_prior_messages =
                is_migration && state.db.session_has_messages(&session_id).unwrap_or(false);
            let migration_guard = if has_prior_messages && let Some(from_key_str) = from_key {
                let from_name = crate::engine_migration::engine_display(from_key_str);
                let to_name = engine.display_name();
                let summary_model = if strategy == mahcode_core::MigrationStrategy::Summarize {
                    crate::engine_bridge_summary::resolve_bridge_model(&state, Some(&session_record))
                        .map(|id| crate::engine_prompt::model_display_label(&state, &id))
                } else {
                    None
                };
                let headline = crate::migration_state::migration_headline(
                    strategy,
                    summary_model.as_deref(),
                    from_name,
                    to_name,
                );
                Some(crate::migration_state::MigrationGuard::start(
                    state.clone(),
                    session_id,
                    crate::migration_state::ActiveMigration {
                        from: from_name.to_string(),
                        from_key: from_key_str.to_string(),
                        to: to_name.to_string(),
                        to_key: engine.key().to_string(),
                        model: model_label.clone(),
                        strategy: strategy.as_str().to_string(),
                        summary_model,
                        headline,
                    },
                ))
            } else {
                None
            };
            let res = tokio::select! {
                _ = cancel_token.cancelled() => {
                    drop(migration_guard);
                    let _ = state.event_bus.publish(SystemEvent::TurnCompleted { session_id, duration_ms: elapsed_ms(start_time) });
                    set_status(&state, session_id, SessionStatus::Idle, Some("cancelled"));
                    clean_up_active_controls(&state, session_id);
                    return;
                }
                res = first_message_with_note(
                    &state,
                    session_id,
                    engine,
                    &user_prompt,
                    is_migration,
                    strategy,
                ) => res,
            };
            if res.has_prior_context
                && let Some(notice) = crate::engine_migration::migration_notice(
                    session_record.last_engine.as_deref(),
                    engine.key(),
                    model_label.clone(),
                    res.carried,
                    res.omitted,
                    true,
                    res.method,
                    res.bridge_model,
                    res.strategy,
                )
            {
                crate::engine_migration::emit_migration_card(&state, session_id, &notice);
                // Record the target engine before finishing the migration guard so
                // any follow-up prompt (including mid-turn steers) sees the new
                // engine and never re-prompts for migration.
                crate::engine_migration::record_last_engine(&state, session_id, engine.key());
                if let Some(guard) = migration_guard {
                    let method_str = match notice.method {
                        crate::engine_bridge_summary::MigrationMethod::Direct => "direct",
                        crate::engine_bridge_summary::MigrationMethod::Bridged => "bridged",
                    };
                    guard.finish(res.carried, res.omitted, method_str);
                }
            }
            res.prompt
        }
    } else {
        // Messages exchanged while another model was active come first,
        // then any model-change / bot-instructions catch-up markers, then the prompt.
        let catch_up = crate::engine_catch_up::resume_catch_up(
            &state,
            session_id,
            synced_at,
            &user_prompt,
        );
        let mut prefixes = Vec::new();
        if let Some(marker) = crate::external_turn::resume_model_catch_up(&state, session_id, engine, model.as_deref()) {
            prefixes.push(marker);
        }
        if let Some(bot_marker) = crate::external_turn::resume_bot_catch_up(&state, session_id, engine, bot_ctx.as_ref()) {
            prefixes.push(bot_marker);
        }
        let prompt = if prefixes.is_empty() {
            user_prompt.clone()
        } else {
            format!("{}\n\n{user_prompt}", prefixes.join("\n"))
        };
        format!("{}{prompt}", catch_up.unwrap_or_default())
    };
    let note = crate::bot_context_inject::attach_to_external_prompt(&state, session_id, &user_prompt, &mut first_prompt);
    let memory_enabled =
        crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents;
    let permission_mode =
        crate::routes_permissions::effective_permission_mode_for_session(&state, &session_record);
    let _mcp_config_guard = crate::external_permissions::prepare_claude_mcp_config(
        &state,
        session_id,
        engine,
        permission_mode,
    );
    let mut cmd = build_command_with_permissions_and_bot(
        engine,
        &bin,
        &workspace_root,
        conversation_id.as_deref(),
        model.as_deref(),
        session_id,
        model_label.as_deref(),
        memory_enabled,
        permission_mode,
        _mcp_config_guard.as_ref().map(|g| g.path()),
        bot_ctx.as_ref(),
    );
    if engine == ExternalEngineKind::ClaudeCode {
        crate::claude_auth::apply(&mut cmd).await;
    }

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let bin_name = engine.binary_name();
            tracing::error!(%session_id, error = %err, binary = %bin_name, "failed to spawn external engine");
            let error = format!("failed to start external agent '{bin_name}': {err}. Make sure '{bin_name}' is installed in your PATH.");
            let _ = state.db.finish_session_run_with_error(&session_id, SessionStatus::Faulted, "spawn_failed", Some(&error));
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged { session_id, status: SessionStatus::Faulted });
            crate::dispatch::publish_error(&state.event_bus, session_id, error);
            clean_up_active_controls(&state, session_id);
            return;
        }
    };
    // Mark the session on this engine as soon as the process is live so
    // mid-turn steers (including resumed bindings) and cancelled/faulted turns
    // reflect the active engine.
    crate::engine_migration::record_last_engine(&state, session_id, engine.key());

    let mut stdin = child.stdin.take();
    // Drain stderr concurrently to prevent a full pipe from blocking the CLI.
    // Keep a bounded tail for diagnostics when the turn fails.
    let stderr_tail = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let stderr_task = child.stderr.take().map(|mut stderr| {
        let tail = stderr_tail.clone();
        tokio::spawn(async move {
        let mut buf = [0_u8; 4096];
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 { break; }
            let mut tail = tail.lock().expect("stderr lock poisoned");
            tail.extend_from_slice(&buf[..n]);
            let excess = tail.len().saturating_sub(65536);
            if excess > 0 { tail.drain(..excess); }
        }
        })
    });
    let mut turn = TurnState::new(engine, session_id, conversation_id);
    if let Some(pipe) = stdin.as_mut()
        && pipe.write_all(encode_user_message(engine, &first_prompt).as_bytes()).await.is_ok()
    {
        let _ = pipe.flush().await;
        turn.prompts_sent = 1;
    }
    // `codex exec` reads one prompt until EOF and cannot take more input, so
    // a steer arriving mid-turn is deferred to a resumed follow-up turn.
    if engine == ExternalEngineKind::Codex {
        stdin = None;
    }
    let mut reader = child.stdout.take().map(|s| BufReader::new(s).lines());
    let mut stdout_refusal = None;
    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(1500));
    let mut deferred_steers: Vec<DeferredSteer> = Vec::new();

    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => {
                tracing::info!(%session_id, "external engine turn cancelled by user");
                let _ = child.kill().await;
                if let Some(task) = &stderr_task { task.abort(); }
                turn.accum.flush(&state, session_id);
                crate::bot_context_inject::settle(&state, note, false);
                let dropped: Vec<_> = deferred_steers.iter().map(|steer| steer.id).collect();
                crate::telegram::answers::resume(&dropped);
                turn.finish_children(&state, false, Some("Stopped: the parent session was cancelled."));
                let _ = state.event_bus.publish(SystemEvent::TurnCompleted { session_id, duration_ms: elapsed_ms(start_time) });
                set_status(&state, session_id, SessionStatus::Idle, Some("cancelled"));
                clean_up_active_controls(&state, session_id);
                return;
            }
            Some(steer) = steer_rx.recv() => {
                turn.accum.clamp_started_before(chrono::Utc::now());
                let (persisted_tx, persisted_rx) = tokio::sync::oneshot::channel();
                let _ = steer.persistence_request.send(persisted_tx);
                let persisted = persisted_rx.await.unwrap_or(false);
                if !persisted {
                    let _ = steer.acknowledgment.send(false);
                    continue;
                }
                let mut line = encode_user_message(engine, &steer.content);
                // A person is waiting and Claude is only waiting too (a polling
                // loop, `sleep; tail`): stop that call so the message is
                // answered now. Real work (a build, tests) is never cut short;
                // the process and its background tasks survive either way.
                let interrupt = steer.interrupt && engine == ExternalEngineKind::ClaudeCode && turn.only_waiting();
                if interrupt {
                    line.insert_str(0, &encode_interrupt_request(&format!("mahcode-steer-{}", steer.id)));
                }
                let written = match stdin.as_mut() {
                    Some(pipe) => pipe.write_all(line.as_bytes()).await.is_ok() && pipe.flush().await.is_ok(),
                    None => false,
                };
                if written {
                    if interrupt {
                        turn.note_interrupt_sent();
                    }
                    tracing::info!(%session_id, "external engine steer forwarded to running process");
                    turn.note_prompt_sent();
                    let _ = steer.acknowledgment.send(true);
                } else {
                    // Stdin already closed (final result seen): run it in a
                    // fresh turn once this process exits; later steers queue
                    // behind it instead of replacing it.
                    crate::telegram::answers::defer(steer.id);
                    deferred_steers.push(DeferredSteer { id: steer.id, content: steer.content, acknowledgment: steer.acknowledgment });
                }
            }
            _ = ticker.tick() => {
                if turn.tick(&state) {
                    stdin = None;
                }
            }
            line_res = async {
                match reader.as_mut() {
                    Some(r) => r.next_line().await,
                    None => Ok(None),
                }
            } => {
                let line = match line_res {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(err) => {
                        tracing::warn!(%session_id, error = %err, "read error from external engine stdout");
                        break;
                    }
                };
                let events = parse_engine_line(engine, &line);
                if events.is_empty() && let Some(error) = fatal_quota_line(&line) {
                    stdout_refusal = Some(error);
                }
                for event in events {
                    if turn.apply(&state, event) {
                        // Every prompt answered and no subagent still working:
                        // EOF lets the engine exit.
                        stdin = None;
                    }
                }
            }
        }
    }

    drop(stdin);
    let exit = child.wait().await;
    if let Some(mut task) = stderr_task
        && tokio::time::timeout(std::time::Duration::from_millis(250), &mut task).await.is_err()
    {
        task.abort();
    }
    let stderr = String::from_utf8_lossy(&stderr_tail.lock().expect("stderr lock poisoned")).trim().to_string();
    turn.accum.flush(&state, session_id);
    // Engines report subagents before exiting, so children still unresolved
    // here finished with the turn (or died with a failed one).
    let refusal = quota_refusal(&turn.final_text);
    let fatal_stderr = stderr.lines().find_map(fatal_quota_line);
    let succeeded_turn = turn.turn_succeeded && !turn.final_text.trim().is_empty()
        && refusal.is_none() && fatal_stderr.is_none() && stdout_refusal.is_none()
        && exit.as_ref().is_ok_and(|status| status.success());
    turn.finish_children_at_exit(&state, succeeded_turn);

    let succeeded = succeeded_turn;
    crate::bot_context_inject::settle(&state, note, succeeded);
    // Record the model the engine context now runs under, so the next resume
    // can detect a model switch.
    if succeeded_turn {
        crate::external_turn::sync_external_identity(&state, session_id, engine, model.as_deref());
        crate::external_turn::sync_bot_prompt_hash(&state, session_id, engine, bot_ctx.as_ref());
        crate::engine_migration::record_last_engine(&state, session_id, engine.key());
        if let Some(cp_id) = pending_checkpoint_id.take() {
            let _ = state.db.clear_pending_external_seed(&cp_id);
        }
    }
    if turn.results == 0 {
        let _ = state.event_bus.publish(SystemEvent::TurnCompleted { session_id, duration_ms: elapsed_ms(start_time) });
    }
    let (status, outcome) = if succeeded { (SessionStatus::Idle, "completed") } else { (SessionStatus::Faulted, "failed") };
    if succeeded {
        set_status(&state, session_id, status, Some(outcome));
    } else {
        let error = turn.last_error.clone().or(refusal)
            .or(stdout_refusal)
            .or(fatal_stderr).or_else(|| quota_refusal(&stderr))
            .or_else(|| (!stderr.is_empty()).then_some(stderr))
            .unwrap_or_else(|| format!("{} exited without a final message", engine.display_name()));
        let _ = state.db.finish_session_run_with_error(&session_id, status, outcome, Some(&error));
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged { session_id, status });
        crate::bot_quota_resume::spawn_check_for_session(&state, session_id);
        crate::dispatch::publish_error(&state.event_bus, session_id, error);
    }
    tracing::info!(%session_id, duration_ms = elapsed_ms(start_time), outcome, "external engine turn finished");
    clean_up_active_controls(&state, session_id);

    // After an Antigravity turn ends, keep tailing its transcript so a
    // self-woken reply (a background task finished) surfaces live in the
    // session instead of waiting for the next reopen.
    if engine == ExternalEngineKind::Antigravity
        && let Some(conv_id) = &conversation_id_for_watcher
        && state
            .processes
            .list(session_id)
            .iter()
            .any(|p| p.engine == ProcessEngine::Antigravity && p.is_running())
    {
        spawn_followup_watcher(state.clone(), session_id, conv_id.clone());
    }

    if !deferred_steers.is_empty() {
        spawn_deferred_steer_turn(state, session_id, deferred_steers, model, engine, bin);
    }
}

fn quota_refusal(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    let lower = lower.strip_prefix("> codex:").unwrap_or(&lower).trim_start();
    ["you've hit your usage limit", "you have hit your usage limit", "individual quota reached", "resource_exhausted", "agy_error"]
        .iter().any(|prefix| lower.starts_with(prefix)).then(|| trimmed.to_string())
}

fn fatal_quota_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    let diagnostic = ["agy_error", "error", "fatal", "[error]", "http 429", "resource_exhausted", "individual quota reached"]
        .iter().any(|prefix| lower.starts_with(prefix))
        || serde_json::from_str::<serde_json::Value>(trimmed).ok().is_some_and(|value| {
            value.get("error").is_some_and(|error| !error.is_null())
                || ["type", "event"].iter().any(|key| value.get(key).and_then(|v| v.as_str()) == Some("error"))
        });
    let quota = ["resource_exhausted", "individual quota reached", "usage limit", "429", "too many requests"]
        .iter().any(|marker| lower.contains(marker));
    (diagnostic && quota).then(|| trimmed.to_string())
}

/// A steer that reached the turn after the engine's stdin closed. It is
/// already persisted (by the steer path) and is acknowledged once queued.
struct DeferredSteer {
    id: mahcode_core::MessageId,
    content: String,
    acknowledgment: tokio::sync::oneshot::Sender<bool>,
}

/// Run every deferred steer, in arrival order, as ONE follow-up engine turn.
///
/// The steers are already in the transcript, so this deliberately bypasses
/// `dispatch_turn_with_message_id`: its `insert_message_once` reports an
/// already-persisted id as `AlreadyPresent`, which leaves no new input and
/// returns without running a turn (the steer would be dropped), while passing
/// no id would insert a duplicate user row. Instead the follow-up takes a
/// turn-queue ticket (so a stop in between discards it), waits for the
/// session turn lock held by the current turn, and starts the engine
/// directly with the joined text; nothing is inserted into the transcript.
fn spawn_deferred_steer_turn(
    state: AppState,
    session_id: SessionId,
    steers: Vec<DeferredSteer>,
    model: Option<String>,
    engine: ExternalEngineKind,
    bin: std::path::PathBuf,
) {
    let ids: Vec<mahcode_core::MessageId> = steers.iter().map(|s| s.id).collect();
    let content = steers.iter().map(|s| s.content.as_str()).collect::<Vec<_>>().join("\n\n");
    for steer in steers {
        let _ = steer.acknowledgment.send(true);
    }
    let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    tokio::spawn(async move {
        let lock = state.db.turn_lock(session_id);
        let _guard = lock.lock().await;
        let current = ticket.is_current();
        drop(ticket);
        crate::telegram::answers::resume(&ids);
        if !current {
            tracing::info!(%session_id, "deferred steers discarded: the session was stopped");
            return;
        }
        let Some((record, workspace_root)) = session_workspace(&state, session_id) else {
            tracing::warn!(%session_id, "deferred steers dropped: session or project missing");
            return;
        };
        for id in &ids {
            let _ = state.db.bump_message_after_latest(&session_id, id);
        }
        mark_steers_synced(&state, session_id, engine, &ids);
        Box::pin(run_external_turn(state, session_id, record, workspace_root, content, model, engine, bin)).await;
    });
}

fn session_workspace(state: &AppState, session_id: SessionId) -> Option<(SessionRecord, std::path::PathBuf)> {
    let record = state.db.get_session(&session_id).ok()??;
    let project = state.db.get_project_by_id(&record.project_id).ok()??;
    let workspace = crate::routes_git::resolve_session_workspace(&project, &record);
    Some((record, workspace))
}

/// The steers travel as the follow-up's prompt, so the resume catch-up
/// (messages newer than the sync point) must not replay them as well.
fn mark_steers_synced(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    ids: &[mahcode_core::MessageId],
) {
    let Ok(messages) = state.db.list_messages(&session_id) else { return };
    if let Some(newest) = messages.iter().filter(|m| ids.contains(&m.id)).map(|m| m.created_at).max() {
        let _ = state.db.touch_engine_sync(&session_id, engine.key(), newest);
    }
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

#[cfg(test)]
#[path = "dispatch_external_e2e_tests.rs"]
mod dispatch_external_e2e_tests;

#[cfg(test)]
#[path = "dispatch_external_claude_e2e_tests.rs"]
mod dispatch_external_claude_e2e_tests;
