//! One-click CLI engine connector: installs a missing CLI (`claude`, `agy`,
//! `codex`), runs its interactive sign-in flow inside a wide pseudo-terminal
//! (`portable_pty`) so browser OAuth launches cleanly on Windows, macOS, and
//! Linux, captures Claude Code's 1-year `setup-token` directly from the PTY
//! stream into `secrets/claude-oauth-token`, and refreshes models automatically.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde::Serialize;

use crate::AppState;
use crate::dispatch_external::ExternalEngineKind;
use crate::error::ServerError;
use crate::onboarding::EngineStatus;

/// Maximum time an automated CLI installation may run.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
/// Maximum time we wait for browser OAuth sign-in to complete.
const AUTH_WATCH_TIMEOUT: Duration = Duration::from_secs(300);
/// Periodic auth-status check while a login PTY is open.
const AUTH_POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Wide PTY so long tokens (`sk-ant-oat01-...`) never line-wrap across rows.
const PTY_COLS: u16 = 512;
const PTY_ROWS: u16 = 40;

/// Lifecycle phase of a one-click engine connection job.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConnectPhase {
    Idle,
    Installing,
    SigningIn,
    Connected,
    Failed,
}

/// Public view returned by `POST /api/models/engines/{id}/connect` and
/// `GET /api/models/engines/{id}/connect`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct ConnectView {
    pub engine: &'static str,
    pub phase: ConnectPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
struct JobState {
    phase: ConnectPhase,
    message: Option<String>,
    updated_at: Instant,
}

static JOBS: LazyLock<Mutex<HashMap<&'static str, JobState>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Parses a route engine slug (`"claude-code"`, `"codex"`, `"antigravity"`).
pub(crate) fn parse_engine(id: &str) -> Option<(ExternalEngineKind, &'static str)> {
    match id {
        "claude-code" => Some((ExternalEngineKind::ClaudeCode, "claude-code")),
        "codex" => Some((ExternalEngineKind::Codex, "codex")),
        "antigravity" => Some((ExternalEngineKind::Antigravity, "antigravity")),
        _ => None,
    }
}

fn lock_jobs() -> std::sync::MutexGuard<'static, HashMap<&'static str, JobState>> {
    JOBS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn set_phase(slug: &'static str, phase: ConnectPhase, message: Option<String>) {
    lock_jobs().insert(
        slug,
        JobState {
            phase,
            message,
            updated_at: Instant::now(),
        },
    );
}

/// Returns the current connect status for `id`.
pub(crate) fn status(id: &str) -> Result<ConnectView, ServerError> {
    let (_, slug) = parse_engine(id)
        .ok_or_else(|| ServerError::BadRequest(format!("unknown engine '{id}'")))?;
    let guard = lock_jobs();
    let (phase, message) = guard
        .get(slug)
        .map(|s| (s.phase, s.message.clone()))
        .unwrap_or((ConnectPhase::Idle, None));
    Ok(ConnectView {
        engine: slug,
        phase,
        message,
    })
}

/// Starts (or reports an already running) one-click connect job for `id`.
pub(crate) fn start(state: AppState, id: &str) -> Result<ConnectView, ServerError> {
    let (engine, slug) = parse_engine(id)
        .ok_or_else(|| ServerError::BadRequest(format!("unknown engine '{id}'")))?;

    let mut guard = lock_jobs();
    if let Some(existing) = guard.get(slug)
        && matches!(existing.phase, ConnectPhase::Installing | ConnectPhase::SigningIn)
        && existing.updated_at.elapsed() < Duration::from_secs(330)
    {
        return Ok(ConnectView {
            engine: slug,
            phase: existing.phase,
            message: existing.message.clone(),
        });
    }
    let initial_phase = if engine.find_binary().is_some() {
        ConnectPhase::SigningIn
    } else {
        ConnectPhase::Installing
    };
    let initial_msg = Some(initial_message(engine, initial_phase));
    guard.insert(
        slug,
        JobState {
            phase: initial_phase,
            message: initial_msg.clone(),
            updated_at: Instant::now(),
        },
    );
    drop(guard);

    tokio::spawn(async move {
        run_connect(state, engine, slug).await;
    });

    Ok(ConnectView {
        engine: slug,
        phase: initial_phase,
        message: initial_msg,
    })
}

fn initial_message(engine: ExternalEngineKind, phase: ConnectPhase) -> String {
    let name = engine.display_name();
    match phase {
        ConnectPhase::Installing => format!("Installing {name} CLI…"),
        ConnectPhase::SigningIn => format!("Opening {name} sign-in in your browser…"),
        _ => String::new(),
    }
}

/// Returns the ordered auth command attempts for `engine`.
///
/// Claude Code tries `setup-token` first (1-year OAuth token) and falls back to
/// `auth login` if `setup-token` does not produce a token (e.g. Console users).
pub(crate) fn auth_attempts(engine: ExternalEngineKind) -> &'static [&'static [&'static str]] {
    match engine {
        ExternalEngineKind::ClaudeCode => &[&["setup-token"], &["auth", "login"]],
        ExternalEngineKind::Antigravity => &[&["login"]],
        ExternalEngineKind::Codex => &[&["login"]],
    }
}

async fn run_connect(state: AppState, engine: ExternalEngineKind, slug: &'static str) {
    let name = engine.display_name();
    let bin = match engine.find_binary() {
        Some(path) => path,
        None => {
            set_phase(slug, ConnectPhase::Installing, Some(format!("Installing {name} CLI…")));
            if let Err(err) = install_cli(engine).await {
                set_phase(slug, ConnectPhase::Failed, Some(err));
                return;
            }
            match engine.find_binary() {
                Some(path) => path,
                None => {
                    set_phase(
                        slug,
                        ConnectPhase::Failed,
                        Some(format!(
                            "{name} CLI finished installing, but its binary was not found on PATH."
                        )),
                    );
                    return;
                }
            }
        }
    };

    // Some CLIs (e.g. Antigravity) may already be signed in immediately after install.
    if crate::onboarding::engine_status_for(engine).await == EngineStatus::Ready {
        finish_connected(&state, slug).await;
        return;
    }

    set_phase(
        slug,
        ConnectPhase::SigningIn,
        Some(match engine {
            ExternalEngineKind::ClaudeCode => {
                "Complete Claude Code sign-in in your browser (sets up a 1-year token).".into()
            }
            _ => format!("Complete {name} sign-in in your browser."),
        }),
    );

    let mut last_err: Option<String> = None;
    for args in auth_attempts(engine) {
        let capture_token = engine == ExternalEngineKind::ClaudeCode && *args == ["setup-token"];
        match run_pty_auth(engine, &bin, args, capture_token).await {
            Ok(AuthOutcome::Connected) => {
                finish_connected(&state, slug).await;
                return;
            }
            Ok(AuthOutcome::NotReady) => {
                // Fall through to next attempt (e.g. `claude auth login`) if any.
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }

    if crate::onboarding::engine_status_for(engine).await == EngineStatus::Ready {
        finish_connected(&state, slug).await;
        return;
    }

    set_phase(
        slug,
        ConnectPhase::Failed,
        Some(last_err.unwrap_or_else(|| format!("{name} sign-in did not complete. Try Connect again."))),
    );
}

enum AuthOutcome {
    Connected,
    NotReady,
}

fn build_pty_command(bin: &Path, args: &[&str]) -> CommandBuilder {
    #[cfg(windows)]
    if let Some(target) = crate::cli_command::resolve_npm_cmd_shim(bin) {
        let mut cmd = match target {
            crate::cli_command::ShimTarget::Exe(exe) => CommandBuilder::new(exe),
            crate::cli_command::ShimTarget::Script { node, script } => {
                let mut c = CommandBuilder::new(node);
                c.arg(script);
                c
            }
        };
        cmd.args(args);
        return cmd;
    }
    let mut cmd = CommandBuilder::new(bin);
    cmd.args(args);
    cmd
}

async fn run_pty_auth(
    engine: ExternalEngineKind,
    bin: &Path,
    args: &[&str],
    capture_claude_token: bool,
) -> Result<AuthOutcome, String> {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: PTY_ROWS,
            cols: PTY_COLS,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("Could not open sign-in terminal: {e}"))?;

    let mut cmd = build_pty_command(bin, args);
    if let Some(home) = mahcode_core::platform::home_dir_or_account() {
        cmd.cwd(home);
    }

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("Could not start {} sign-in: {e}", engine.display_name()))?;
    drop(pair.slave);

    let mut killer = child.clone_killer();
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| format!("Could not read sign-in output: {e}"))?;
    let _master = pair.master;

    let (chunk_tx, mut chunk_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            let text = String::from_utf8_lossy(&buf[..n]).into_owned();
            if chunk_tx.send(text).is_err() {
                break;
            }
        }
    });

    let (exit_tx, mut exit_rx) = tokio::sync::oneshot::channel::<bool>();
    std::thread::spawn(move || {
        let ok = child.wait().map(|s| s.success()).unwrap_or(false);
        let _ = exit_tx.send(ok);
    });

    let deadline = tokio::time::Instant::now() + AUTH_WATCH_TIMEOUT;
    let mut poll = tokio::time::interval(AUTH_POLL_INTERVAL);
    poll.tick().await;

    let mut output = String::new();
    let mut stream_closed = false;

    loop {
        if tokio::time::Instant::now() >= deadline {
            let _ = killer.kill();
            return Err(format!(
                "Timed out waiting for {} sign-in. Try Connect again.",
                engine.display_name()
            ));
        }

        tokio::select! {
            chunk = chunk_rx.recv(), if !stream_closed => {
                match chunk {
                    Some(text) => {
                        output.push_str(&text);
                        if capture_claude_token
                            && let Some(token) = crate::claude_auth::extract_setup_token_streaming(&output, false)
                        {
                            if let Err(err) = crate::claude_auth::save_long_lived_token(&token).await {
                                tracing::warn!(error = %err, "failed to save Claude setup-token");
                            } else {
                                let _ = killer.kill();
                                return Ok(AuthOutcome::Connected);
                            }
                        }
                    }
                    None => {
                        stream_closed = true;
                    }
                }
            }
            _ = &mut exit_rx => {
                // Drain remaining PTY bytes briefly before checking final output.
                tokio::time::sleep(Duration::from_millis(250)).await;
                while let Ok(text) = chunk_rx.try_recv() {
                    output.push_str(&text);
                }
                break;
            }
            _ = poll.tick() => {
                if !capture_claude_token
                    && crate::onboarding::engine_status_for(engine).await == EngineStatus::Ready
                {
                    let _ = killer.kill();
                    return Ok(AuthOutcome::Connected);
                }
            }
        }
    }

    if capture_claude_token
        && let Some(token) = crate::claude_auth::extract_setup_token_streaming(&output, true)
        && crate::claude_auth::save_long_lived_token(&token).await.is_ok()
    {
        return Ok(AuthOutcome::Connected);
    }

    if crate::onboarding::engine_status_for(engine).await == EngineStatus::Ready {
        return Ok(AuthOutcome::Connected);
    }

    Ok(AuthOutcome::NotReady)
}

async fn finish_connected(state: &AppState, slug: &'static str) {
    crate::model_cache::refresh_engine_models(&state.discovered_models, slug).await;
    let check = crate::engine_status::STATUSES.begin();
    crate::engine_status::run_check(state, check).await;
    set_phase(slug, ConnectPhase::Connected, None);
}

/// Runs the official OS installer for `engine`.
async fn install_cli(engine: ExternalEngineKind) -> Result<(), String> {
    let mut cmd = build_install_command(engine)?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(INSTALL_TIMEOUT, crate::child_tree::output(&mut cmd))
        .await
        .map_err(|_| format!("Timed out installing {} CLI.", engine.display_name()))?
        .map_err(|e| format!("Could not start {} installer: {e}", engine.display_name()))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = stderr
        .lines()
        .chain(stdout.lines())
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("installer exited with an error")
        .trim();
    Err(format!("{} install failed: {detail}", engine.display_name()))
}

#[cfg(windows)]
fn build_install_command(engine: ExternalEngineKind) -> Result<tokio::process::Command, String> {
    match engine {
        ExternalEngineKind::ClaudeCode => {
            let mut cmd = tokio::process::Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $ProgressPreference = 'SilentlyContinue'; irm https://claude.ai/install.ps1 | iex",
            ]);
            Ok(cmd)
        }
        ExternalEngineKind::Antigravity => {
            let mut cmd = tokio::process::Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $ProgressPreference = 'SilentlyContinue'; irm https://antigravity.google/cli/install.ps1 | iex",
            ]);
            Ok(cmd)
        }
        ExternalEngineKind::Codex => {
            let npm = find_npm_binary().ok_or_else(|| {
                "Codex CLI needs Node.js (npm). Install Node.js first, then click Connect again."
                    .to_string()
            })?;
            let mut cmd = tokio::process::Command::new(npm);
            cmd.args(["install", "-g", "@openai/codex"]);
            Ok(cmd)
        }
    }
}

#[cfg(not(windows))]
fn build_install_command(engine: ExternalEngineKind) -> Result<tokio::process::Command, String> {
    match engine {
        ExternalEngineKind::ClaudeCode => {
            let mut cmd = tokio::process::Command::new("sh");
            cmd.args(["-c", "curl -fsSL https://claude.ai/install.sh | sh"]);
            Ok(cmd)
        }
        ExternalEngineKind::Antigravity => {
            let mut cmd = tokio::process::Command::new("sh");
            cmd.args(["-c", "curl -fsSL https://antigravity.google/cli/install.sh | sh"]);
            Ok(cmd)
        }
        ExternalEngineKind::Codex => {
            let npm = find_npm_binary().ok_or_else(|| {
                "Codex CLI needs Node.js (npm). Install Node.js first, then click Connect again."
                    .to_string()
            })?;
            let mut cmd = tokio::process::Command::new(npm);
            cmd.args(["install", "-g", "@openai/codex"]);
            Ok(cmd)
        }
    }
}

fn find_npm_binary() -> Option<PathBuf> {
    let dirs = crate::windows_path::fresh_path_dirs();
    #[cfg(windows)]
    {
        mahcode_core::platform::find_executable_in_dirs("npm.cmd", dirs.clone())
            .or_else(|| mahcode_core::platform::find_executable_in_dirs("npm", dirs))
    }
    #[cfg(not(windows))]
    {
        mahcode_core::platform::find_executable_in_dirs("npm", dirs)
    }
}

#[cfg(test)]
#[path = "engine_connect_tests.rs"]
mod tests;
