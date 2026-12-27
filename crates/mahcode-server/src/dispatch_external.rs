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
use mahcode_agent::{SkillRegistry, WaitingSteers};
use mahcode_core::{ProcessEngine, ProcessHost, SessionId, SessionStatus, SystemEvent};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::AppState;
use crate::db::SessionRecord;
pub use crate::external_stream::{
    ExternalChild, ExternalEngineEvent, encode_user_message, engine_call_id, parse_engine_line,
    parse_external_stream_line,
};
use crate::external_events::TurnState;
use crate::external_steer::{EngineSteers, Forced};
use crate::external_turn::{build_command_with_permissions_and_bot, elapsed_ms};

use crate::antigravity_followup::spawn_followup_watcher;
use crate::engine_prompt::bot_prompt_context;
use crate::engine_switch::SwitchPlan;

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
    crate::cli_command::find_engine_binary("MAHCODE_CLAUDE_BIN", "claude")
}

/// Formats a runnable login command for `engine`, using its short CLI name
/// when `bin`'s directory is on the fresh `PATH` or the full path (using
/// PowerShell's call operator `& "..."` when a Windows path contains spaces).
pub(crate) fn login_command_for_binary(
    short_name: &str,
    login_args: &str,
    bin: &Path,
    on_path: bool,
) -> String {
    login_command_for_binary_os(short_name, login_args, bin, on_path, cfg!(windows))
}

pub(crate) fn login_command_for_binary_os(
    short_name: &str,
    login_args: &str,
    bin: &Path,
    on_path: bool,
    is_windows: bool,
) -> String {
    if on_path {
        return format!("{short_name} {login_args}");
    }
    let display = bin.display().to_string();
    if display.contains(char::is_whitespace) {
        if is_windows {
            format!("& \"{display}\" {login_args}")
        } else {
            format!("\"{display}\" {login_args}")
        }
    } else {
        format!("{display} {login_args}")
    }
}

/// Returns the user-facing shell label for running `login_cmd`.
pub(crate) fn login_shell_label(login_cmd: &str) -> &'static str {
    if login_cmd.starts_with("& ") {
        "in PowerShell"
    } else {
        "in a terminal"
    }
}

/// Returns the user-facing login command for an external engine binary.
pub(crate) fn engine_login_command(engine: ExternalEngineKind, bin: &Path) -> String {
    let login_args = match engine {
        ExternalEngineKind::ClaudeCode => "auth login",
        ExternalEngineKind::Codex => "login",
        ExternalEngineKind::Antigravity => "login",
    };
    let on_path = crate::windows_path::is_dir_on_fresh_path(bin);
    login_command_for_binary(engine.binary_name(), login_args, bin, on_path)
}

/// Rewrites misleading external-CLI sign-out messages into actionable
/// commands that actually work outside mahcode.
pub(crate) fn rewrite_external_error(
    engine: ExternalEngineKind,
    bin: &Path,
    raw: String,
) -> String {
    if engine == ExternalEngineKind::ClaudeCode {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("please run /login") || lower.contains("run /login") {
            let cmd = engine_login_command(engine, bin);
            let shell = login_shell_label(&cmd);
            return format!(
                "Claude Code is not signed in. Run `{cmd}` {shell}, then try again."
            );
        }
    }
    raw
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
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_external_turn(
    state: AppState,
    session_id: SessionId,
    session_record: &SessionRecord,
    workspace_root: &Path,
    user_prompt: &str,
    model: Option<&str>,
    engine: ExternalEngineKind,
    switch: SwitchPlan,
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
        run_external_turn(state, session_id, session_record, workspace_root, user_prompt, model, engine, bin, switch).await;
    })
}

fn register_controls(state: &AppState, session_id: SessionId, workspace_root: &Path) -> (CancellationToken, tokio::sync::mpsc::UnboundedReceiver<SteerInput>, WaitingSteers) {
    let cancel_token = CancellationToken::new();
    state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .insert(session_id, cancel_token.clone());
    let (steer_tx, steer_rx) = tokio::sync::mpsc::unbounded_channel::<SteerInput>();
    let skills = SkillRegistry::discover(workspace_root);
    let waiting = crate::session_steer::waiting_for(state, session_id);
    state
        .active_steers
        .write()
        .expect("steer map lock poisoned")
        .insert(session_id, crate::routes::ActiveSteerSession { sender: steer_tx, skills, waiting: waiting.clone(), forceable: false });
    (cancel_token, steer_rx, waiting)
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
    switch: SwitchPlan,
) {
    let policy = crate::personal::policy_for(&state.db, session_id);
    let locked = policy.as_ref().is_some_and(|p| p.locked());
    if locked
        && let Some(reason) = crate::personal::lock::sandbox::turn_refusal_for(std::env::consts::OS)
    {
        crate::dispatch::publish_error(&state.event_bus, session_id, reason.to_string());
        return;
    }
    if engine == ExternalEngineKind::Antigravity
        && !crate::antigravity_discovery::is_antigravity_signed_in(&bin).await
    {
        let cmd = engine_login_command(engine, &bin);
        let shell = login_shell_label(&cmd);
        let error = format!(
            "Antigravity is not signed in. Run `{cmd}` {shell}, then try again."
        );
        fail_to_start(&state, session_id, "signed_out", error);
        return;
    }
    let (cancel_token, mut steer_rx, waiting) = register_controls(&state, session_id, &workspace_root);
    if crate::quota_block::is_different_quota_lane(
        session_record.selected_model.as_deref(),
        session_record.last_engine.as_deref(),
        model.as_deref(),
    ) {
        crate::quota_block::clear_quota_blocked_and_publish(&state, session_id);
    }
    set_status(&state, session_id, SessionStatus::Running, None);
    let start_time = Instant::now();
    // Locking or unlocking leaves the conversation behind; its history goes along.
    let (binding, left_behind) = crate::engine_switch::resumable_binding(&state, session_id, engine);
    let conversation_id = binding.as_ref().map(|b| b.conversation_id.clone());
    let synced_at = binding.as_ref().and_then(|b| b.synced_at);
    let conversation_id_for_watcher = conversation_id.clone();
    let bot_ctx = bot_prompt_context(&state, session_id);
    let model_label = crate::external_turn::engine_model_label(&state, model.as_deref());
    // Decided BEFORE this turn stamps the model (compares to the previous one).
    let turn = crate::engine_first_message::Turn {
        session: &session_record,
        engine,
        user_prompt: &user_prompt,
        model: model.as_deref(),
        model_label: model_label.clone(),
        bot: bot_ctx.as_ref(),
        switch,
        left_behind,
    };
    let first = match conversation_id {
        None => crate::engine_first_message::new_conversation(&state, turn),
        Some(_) => crate::engine_first_message::resumed_conversation(&state, turn, synced_at),
    };
    let crate::engine_first_message::FirstPrompt { prompt: mut first_prompt, seed_checkpoint, charter_changed } = first;
    let mut pending_checkpoint_id = seed_checkpoint;
    let note = crate::bot_context_inject::attach_to_external_prompt(&state, session_id, &user_prompt, &mut first_prompt);
    let memory_enabled =
        crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents;
    let permission_mode =
        crate::routes_permissions::effective_permission_mode_for_session(&state, &session_record);
    let restricted = policy
        .map(|policy| crate::personal::engines::prepare(&state, &policy, engine, session_id))
        .transpose();
    let restricted = match restricted {
        Ok(restricted) => restricted,
        Err(err) => {
            let error = format!("could not set up the folder lock: {err}");
            fail_to_start(&state, session_id, "lock_setup_failed", error);
            return;
        }
    };
    if let Some(note) = restricted.as_ref().and_then(|launch| launch.note.as_deref())
        && (conversation_id.is_none() || charter_changed)
    {
        first_prompt = format!("{note}\n\n{first_prompt}");
    }
    let cwd = restricted.as_ref().and_then(|launch| launch.cwd.as_deref());
    let _mcp_config_guard = match restricted {
        Some(_) => None,
        None => crate::external_permissions::prepare_claude_mcp_config(
            &state,
            session_id,
            engine,
            permission_mode,
        ),
    };
    let mut cmd = build_command_with_permissions_and_bot(
        engine,
        &bin,
        cwd.unwrap_or(&workspace_root),
        conversation_id.as_deref(),
        model.as_deref(),
        session_id,
        model_label.as_deref(),
        memory_enabled,
        permission_mode,
        _mcp_config_guard.as_ref().map(|g| g.path()),
        bot_ctx.as_ref(),
        restricted.as_ref().map(|launch| launch.args.as_slice()),
    );
    if let Some(launch) = &restricted {
        cmd.envs(launch.env.iter().map(|(key, value)| (key, value)));
    }
    if engine == ExternalEngineKind::ClaudeCode {
        crate::claude_auth::apply(&mut cmd).await;
        if locked {
            cmd.envs(crate::personal::engines::LOCKED_CLAUDE_ENV);
        }
    }

    crate::child_tree::prepare(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let bin_name = engine.binary_name();
            tracing::error!(%session_id, error = %err, binary = %bin_name, "failed to spawn external engine");
            let error = format!("failed to start external agent '{bin_name}': {err}. Make sure '{bin_name}' is installed in your PATH.");
            fail_to_start(&state, session_id, "spawn_failed", error);
            return;
        }
    };
    let _tree_guard = match crate::child_tree::adopt(&mut child) {
        Ok(guard) => guard,
        Err(err) => {
            let bin_name = engine.binary_name();
            tracing::error!(%session_id, error = %err, binary = %bin_name, "failed to adopt external engine into process tree");
            let error = format!("failed to start external agent '{bin_name}': {err}.");
            fail_to_start(&state, session_id, "spawn_failed", error);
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
    let mut steers = EngineSteers::new(engine, waiting);
    let force_requested = steers.waiting.clone();
    let mut ended_to_deliver = false;

    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => {
                tracing::info!(%session_id, "external engine turn cancelled by user");
                _tree_guard.kill();
                let _ = child.kill().await;
                if let Some(task) = &stderr_task { task.abort(); }
                turn.accum.flush(&state, session_id);
                crate::bot_context_inject::settle(&state, note, false);
                turn.finish_children(&state, false, Some("Stopped: the parent session was cancelled."));
                steers.discard();
                let _ = state.event_bus.publish(SystemEvent::TurnCompleted { session_id, duration_ms: elapsed_ms(start_time) });
                set_status(&state, session_id, SessionStatus::Idle, Some("cancelled"));
                clean_up_active_controls(&state, session_id);
                return;
            }
            Some(steer) = steer_rx.recv() => {
                turn.accum.clamp_started_before(chrono::Utc::now());
                steers.deliver(&mut turn, &mut stdin, steer).await;
            }
            () = force_requested.forced() => {
                if steers.force(&mut turn, &mut stdin).await == Forced::EndProcess {
                    _tree_guard.kill();
                    let _ = child.kill().await;
                    ended_to_deliver = true;
                    break;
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
                if events.is_empty() && let Some(error) = crate::quota_block::detect_fatal_quota_line(&line) {
                    stdout_refusal = Some(error);
                }
                for event in events {
                    if turn.apply(&state, event) {
                        // Every prompt answered and no subagent still working:
                        // EOF lets the engine exit.
                        stdin = None;
                    }
                }
                steers.release_taken(&turn);
            }
        }
    }

    // Messages still in the channel are delivered with the forced one.
    if ended_to_deliver {
        stdin = None;
        while let Ok(steer) = steer_rx.try_recv() {
            steers.deliver(&mut turn, &mut stdin, steer).await;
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
    // Ended by us to deliver a message: neither a failure nor a stop. The
    // follow-up turn continues the same engine conversation.
    if ended_to_deliver {
        turn.finish_children(&state, false, Some("Interrupted by the user's message."));
        crate::bot_context_inject::settle(&state, note, false);
        if turn.results == 0 {
            let _ = state.event_bus.publish(SystemEvent::TurnCompleted { session_id, duration_ms: elapsed_ms(start_time) });
        }
        if cancel_token.is_cancelled() {
            steers.discard();
        }
        set_status(&state, session_id, SessionStatus::Idle, Some("completed"));
        clean_up_active_controls(&state, session_id);
        steers.finish(state, session_id, model, bin);
        return;
    }
    // Engines report subagents before exiting, so children still unresolved
    // here finished with the turn (or died with a failed one).
    let refusal = crate::quota_block::detect_quota_refusal(engine, &turn.final_text);
    let fatal_stderr = stderr.lines().find_map(crate::quota_block::detect_fatal_quota_line);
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
        crate::quota_block::clear_quota_blocked_and_publish(&state, session_id);
        set_status(&state, session_id, status, Some(outcome));
    } else {
        let explicit_quota = refusal
            .clone()
            .or_else(|| stdout_refusal.clone())
            .or_else(|| fatal_stderr.clone())
            .or_else(|| crate::quota_block::detect_quota_refusal(engine, &stderr));
        let raw_error = turn.last_error.clone().or(refusal)
            .or(stdout_refusal)
            .or(fatal_stderr).or_else(|| crate::quota_block::detect_quota_refusal(engine, &stderr))
            .or_else(|| (!stderr.is_empty()).then_some(stderr))
            .unwrap_or_else(|| format!("{} exited without a final message", engine.display_name()));
        let error = rewrite_external_error(engine, &bin, raw_error);
        let provider = crate::quota_block::engine_to_provider(engine);
        let cached_usage = crate::bot_quota_resume::read_cached_provider_usage(&state, provider);
        let raw_failed = !turn.turn_succeeded
            || turn.final_text.trim().is_empty()
            || !exit.as_ref().is_ok_and(|s| s.success());
        let cached_exhausted = raw_failed
            && cached_usage
                .as_ref()
                .and_then(|u| crate::quota_block::find_exhausted_window(u, model.as_deref()))
                .is_some();
        if explicit_quota.is_some() || cached_exhausted {
            let now = chrono::Utc::now();
            let raw_message = explicit_quota.unwrap_or_else(|| error.clone());
            let mut info = crate::quota_block::build_quota_block_info(
                provider,
                raw_message,
                cached_usage.as_ref(),
                model.as_deref(),
                now,
                None,
            );
            let exhausted_group = cached_usage
                .as_ref()
                .and_then(|u| crate::quota_block::find_exhausted_window(u, model.as_deref()));
            let (group_label, multi_group, used_fraction) = match (&cached_usage, exhausted_group) {
                (Some(u), Some((g, w))) => (g.label.as_str(), u.groups.len() > 1, w.used_fraction),
                _ => ("All models", false, 1.0),
            };
            let resume_dt = info
                .resume_at
                .as_deref()
                .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
                .map(|dt| dt.with_timezone(&chrono::Utc));
            // Always schedule a wake-up automation on an actual quota hit (even
            // when `quota_resume_enabled` is unchecked).
            let auto_resume_at = crate::quota_block::ensure_auto_resume_for_session(
                &state,
                session_id,
                provider,
                group_label,
                multi_group,
                used_fraction,
                resume_dt,
                now,
            );
            info.auto_resume_scheduled = auto_resume_at.is_some();
            info.auto_resume_at = auto_resume_at.map(crate::quota_block::format_rfc3339_secs);
            let _ = state.db.set_session_quota_blocked(&session_id, Some(&info));
            let marker = crate::quota_block::format_quota_limit_marker(&info);
            crate::quota_block::persist_quota_limit_card(&state, session_id, engine, &marker);
        }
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

    steers.finish(state, session_id, model, bin);
}

/// End a turn whose engine never ran.
fn fail_to_start(state: &AppState, session_id: SessionId, outcome: &str, error: String) {
    let _ = state.db.finish_session_run_with_error(&session_id, SessionStatus::Faulted, outcome, Some(&error));
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged { session_id, status: SessionStatus::Faulted });
    crate::dispatch::publish_error(&state.event_bus, session_id, error);
    clean_up_active_controls(state, session_id);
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

#[cfg(all(test, unix))]
#[path = "dispatch_external_e2e_tests.rs"]
mod dispatch_external_e2e_tests;

#[cfg(all(test, unix))]
#[path = "dispatch_external_claude_e2e_tests.rs"]
mod dispatch_external_claude_e2e_tests;
