//! `shell` tool.
//!
//! Executes a shell command inside the caller's workspace directory,
//! captures stdout and stderr, supports model-chosen timeouts, and guards
//! against unbounded output. With a daemon [`mahcode_core::ProcessHost`]
//! commands can run in the background (see [`crate::shell_background`]).

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time::Instant;

use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionCapability, PermissionDecision, PermissionMode,
    PermissionRequest, ToolContext, ToolError,
};
use mahcode_core::{ProcessHost, ScrubSensitiveEnv, ToolResult};

use crate::process_group::ProcessGroupGuard;
use crate::shell_background::{
    self as bg, INITIAL_WINDOW, RESULT_TAIL_BYTES, promoted_text, track_leftover,
};
use crate::shell_capture::{Capture, WaitOutcome, exited_output, tail_text, wait_for_child};

// ---------------------------------------------------------------------------
// ShellArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`ShellTool`].
#[derive(Debug, Deserialize)]
pub struct ShellArgs {
    /// The shell command to execute.
    pub command: String,
    /// Foreground timeout in milliseconds. Defaults to [`DEFAULT_TIMEOUT_MS`],
    /// clamped to [`MAX_TIMEOUT_MS`].
    pub timeout_ms: Option<u64>,
    /// Start the command as a background process (needs the daemon).
    #[serde(default)]
    pub background: bool,
    /// Optional short label for the process.
    #[serde(default)]
    pub description: Option<String>,
}

/// Default foreground timeout (2 minutes).
pub const DEFAULT_TIMEOUT_MS: u64 = 120_000;
/// Largest accepted foreground timeout (2 hours).
pub const MAX_TIMEOUT_MS: u64 = 7_200_000;
const MAX_OUTPUT_BYTES: usize = 100_000;
/// After the leader exits, how long to wait for descendants to release the
/// pipes before treating them as leftovers (daemon mode only).
const LEFTOVER_DRAIN_GRACE: Duration = Duration::from_millis(250);

const DESCRIPTION: &str = "Executes a command with `sh -c` in the workspace directory and returns its combined stdout/stderr (truncated when very large). Choose `timeout_ms` to fit the command (default 120000 = 2 min, max 7200000 = 2 h): short for quick checks, longer for builds and test suites. Use `background: true` for servers, watchers, dev servers and long deploys — the call returns a process id and the first output after about a second while the command keeps running. A foreground command that outlives its timeout is moved to a background process (not killed) when the daemon is available; processes left running in the command's process group (`cmd &`) are tracked the same way. Follow up with process_output (read the log), process_kill (stop it) and process_list; the session receives a message when a background process finishes. Do not use it to change files (no `sed -i`, `python`/`perl` rewrite scripts, heredocs or `>` redirects into source files): use `edit` / `patch` for changes and `write` for new files, so every change shows as a reviewable diff.";

// ---------------------------------------------------------------------------
// ShellTool
// ---------------------------------------------------------------------------

/// `shell` tool.
///
/// Executes `command` with `sh -c` inside the tool context's workspace
/// directory, capturing stdout and stderr. Combined output is truncated at
/// [`MAX_OUTPUT_BYTES`] bytes.
///
/// On unix the command leads its own process group. Cancellation sends
/// `SIGTERM` then (after a short grace) `SIGKILL` to the whole group;
/// dropping the execute future (turn cancelled by the runner) sends
/// `SIGKILL` to the group immediately. Promoted and background processes are
/// owned by the process host and survive turn cancellation. Without a host a
/// timeout kills the group as before.
#[derive(Debug, Default, Clone, Copy)]
pub struct ShellTool;

impl AsyncTool for ShellTool {
    fn name(&self) -> &str {
        "shell"
    }

    fn description(&self) -> &str {
        DESCRIPTION
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The shell command to execute."
                },
                "timeout_ms": {
                    "type": "integer",
                    "description": "Foreground timeout in milliseconds, chosen to fit the command. Defaults to 120000 (2 minutes); maximum 7200000 (2 hours). When it elapses the command is moved to a background process (not killed) if the daemon is available, otherwise it is terminated."
                },
                "background": {
                    "type": "boolean",
                    "description": "Run as a background process (servers, watchers, long deploys): returns the process id and initial output after about 1 second. Defaults to false."
                },
                "description": {
                    "type": "string",
                    "description": "Optional short label describing what the command does."
                }
            },
            "required": ["command"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let args: ShellArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse shell arguments: {e}"))
            })?;
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            if matches!(
                ctx.permission_mode,
                PermissionMode::Ask | PermissionMode::AcceptEdits
            ) {
                request_shell_permission(ctx, call_id, &args.command).await?;
            }
            if args.background {
                run_background(ctx, call_id, &args).await
            } else {
                run_foreground(ctx, call_id, &args).await
            }
        })
    }
}

/// Ask the host permission coordinator before executing a shell command in
/// `ask` or `accept-edits` mode.
async fn request_shell_permission(
    ctx: &ToolContext,
    call_id: &str,
    command: &str,
) -> Result<(), ToolError> {
    let Some(service) = &ctx.permission_service else {
        return Err(ToolError::PermissionDenied {
            canonical_path: format!(
                "no approval channel available for {}",
                ctx.permission_mode.as_str()
            ),
            capability: PermissionCapability::Shell,
        });
    };
    let request = PermissionRequest {
        session_id: ctx.session_id,
        prompt_session_id: ctx.permission_prompt_session_id.unwrap_or(ctx.session_id),
        message_id: ctx.message_id,
        call_id: call_id.to_string(),
        workspace_root: ctx.workspace_dir.clone(),
        tool_name: "shell".to_string(),
        arguments: json!({ "command": command }),
        canonical_target: ctx.workspace_dir.clone(),
        suggested_directory: ctx.workspace_dir.clone(),
        capability: PermissionCapability::Shell,
        protected_path: false,
        detail: Some(command.to_string()),
    };
    match service
        .request_permission(request, Arc::clone(&ctx.cancellation_flag))
        .await?
    {
        PermissionDecision::AllowOnce | PermissionDecision::AllowDirectory => {
            if ctx.is_cancelled() {
                Err(ToolError::Cancelled)
            } else {
                Ok(())
            }
        }
        PermissionDecision::Deny => Err(ToolError::PermissionDenied {
            canonical_path: command.to_string(),
            capability: PermissionCapability::Shell,
        }),
    }
}

/// Spawn `sh -c command` as the leader of a fresh process group.
fn spawn_shell(
    ctx: &ToolContext,
    command_text: &str,
    stdout: std::process::Stdio,
    stderr: std::process::Stdio,
) -> Result<tokio::process::Child, ToolError> {
    let mut command = match &ctx.command_prefix {
        None => {
            let mut command = tokio::process::Command::new("sh");
            command
                .scrub_sensitive_env()
                .env(mahcode_core::env_scrub::TOOL_PROCESS_ENV, "1");
            command
        }
        Some(prefix) => sandboxed(prefix)?,
    };
    // Lead a fresh process group so cancellation can kill every descendant
    // (pipelines, `&` jobs, `sleep`), not just `sh`.
    #[cfg(unix)]
    command.process_group(0);
    command
        .arg("-c")
        .arg(command_text)
        .current_dir(&ctx.workspace_dir)
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        // On unix the `ProcessGroupGuard` kills the whole group on drop;
        // leaving `kill_on_drop` off lets promoted processes survive the
        // daemon dropping their pump task. Elsewhere it is the only guard.
        .kill_on_drop(!cfg!(unix))
        .spawn()
        .map_err(|e| ToolError::ExecutionFailed(format!("failed to spawn shell command: {e}")))
}

/// `prefix… sh`: the sandbox launcher gets none of the daemon's environment
/// (it stays readable inside as the sandbox's first process) and no
/// descriptors beyond the standard three.
fn sandboxed(prefix: &[String]) -> Result<tokio::process::Command, ToolError> {
    let (launcher, rest) = prefix
        .split_first()
        .ok_or_else(|| ToolError::Internal("empty command sandbox".to_string()))?;
    let mut command = tokio::process::Command::new(launcher);
    command.env_clear().args(rest).arg("sh");
    #[cfg(target_os = "linux")]
    // SAFETY: a single async-signal-safe syscall between fork and exec.
    unsafe {
        command.pre_exec(|| {
            const CLOSE_RANGE_CLOEXEC: libc::c_uint = 4;
            let done = libc::syscall(libc::SYS_close_range, 3, u32::MAX, CLOSE_RANGE_CLOEXEC);
            if done == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        });
    }
    Ok(command)
}

fn take_pipes(
    child: &mut tokio::process::Child,
) -> Result<(tokio::process::ChildStdout, tokio::process::ChildStderr), ToolError> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ToolError::ExecutionFailed("failed to capture stdout pipe".to_string()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| ToolError::ExecutionFailed("failed to capture stderr pipe".to_string()))?;
    Ok((stdout, stderr))
}

fn result(call_id: &str, output: String, is_error: bool) -> ToolResult {
    ToolResult {
        call_id: call_id.to_string(),
        output,
        is_error,
        images: Vec::new(),
    }
}

async fn run_foreground(
    ctx: &ToolContext,
    call_id: &str,
    args: &ShellArgs,
) -> Result<ToolResult, ToolError> {
    let timeout = args
        .timeout_ms
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .min(MAX_TIMEOUT_MS);
    let host = ctx.process_host.clone();
    let started = Instant::now();
    let mut child = spawn_shell(
        ctx,
        &args.command,
        std::process::Stdio::piped(),
        std::process::Stdio::piped(),
    )?;
    let pid = child.id();
    // Kills the group if this future is dropped (turn cancelled) before the
    // command finishes or is handed to the host.
    let mut group = ProcessGroupGuard::new(&child);
    let (mut stdout, mut stderr) = take_pipes(&mut child)?;
    let mut cap = Capture::default();
    let outcome = wait_for_child(
        ctx,
        &mut child,
        &mut stdout,
        &mut stderr,
        &mut cap,
        started + Duration::from_millis(timeout),
        host.as_ref().map(|_| LEFTOVER_DRAIN_GRACE),
    )
    .await;

    match (outcome, host) {
        (Ok(WaitOutcome::Exited), host) => {
            // Normal exit: never signal the group. Surviving members (e.g.
            // `nohup cmd >/dev/null 2>&1 &`) become a tracked leftover.
            group.disarm();
            let note =
                host.and_then(|host| track_leftover(&host, ctx, call_id, &args.command, pid, None));
            Ok(exited_result(call_id, &cap, note))
        }
        (Ok(WaitOutcome::LeaderExitedPipesOpen | WaitOutcome::TimedOut), Some(host))
            if cap.exit_status.is_some() =>
        {
            // The leader is done but descendants still hold the pipes.
            group.disarm();
            let note = track_leftover(
                &host,
                ctx,
                call_id,
                &args.command,
                pid,
                Some((stdout, stderr)),
            );
            Ok(exited_result(call_id, &cap, note))
        }
        (Ok(WaitOutcome::TimedOut), Some(host)) => {
            match bg::register_native(host.as_ref(), ctx, call_id, args.command.clone(), pid) {
                Ok(process) => {
                    group.disarm();
                    host.append_output(&process.id, &cap.combined());
                    let text = promoted_text(
                        &process.id,
                        pid,
                        started.elapsed(),
                        &tail_text(&cap.combined(), RESULT_TAIL_BYTES),
                    );
                    bg::spawn_pump(host, process.id, child, Some(stdout), Some(stderr));
                    Ok(result(call_id, text, false))
                }
                Err(error) => {
                    group.terminate(&mut child).await;
                    Ok(result(
                        call_id,
                        format!(
                            "Command timed out after {timeout}ms (could not move it to the background: {error})"
                        ),
                        true,
                    ))
                }
            }
        }
        (Ok(WaitOutcome::TimedOut | WaitOutcome::LeaderExitedPipesOpen), None) => {
            // No host: terminate the whole group and reap the leader.
            group.terminate(&mut child).await;
            Ok(result(
                call_id,
                format!("Command timed out after {timeout}ms"),
                true,
            ))
        }
        (Ok(WaitOutcome::LeaderExitedPipesOpen), Some(_)) => {
            unreachable!("leader exit is recorded before the drain grace elapses")
        }
        (Ok(WaitOutcome::Cancelled), _) => {
            group.terminate(&mut child).await;
            Err(ToolError::Cancelled)
        }
        (Err(e), _) => {
            group.terminate(&mut child).await;
            Err(ToolError::ExecutionFailed(format!(
                "failed to wait for shell command: {e}"
            )))
        }
    }
}

fn exited_result(call_id: &str, cap: &Capture, leftover_note: Option<String>) -> ToolResult {
    let status = cap.exit_status.expect("exited results carry a status");
    let mut output = exited_output(cap, status, MAX_OUTPUT_BYTES);
    if let Some(note) = leftover_note {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(&note);
    }
    result(call_id, output, !status.success())
}

async fn run_background(
    ctx: &ToolContext,
    call_id: &str,
    args: &ShellArgs,
) -> Result<ToolResult, ToolError> {
    let host: Arc<dyn ProcessHost> = ctx.process_host.clone().ok_or_else(|| {
        ToolError::InvalidArguments(
            "background: true needs the mahcode daemon to track the process, and none is available here; run the command in the foreground (set timeout_ms to fit it) instead".to_string(),
        )
    })?;
    // The child writes straight into the host log file (no pipes to the
    // daemon), so it keeps running and logging across a daemon restart.
    let mut process = bg::native_record(ctx, call_id, args.command.clone(), None);
    let (log_path, log) = bg::open_log(host.as_ref(), &process.id).map_err(|error| {
        ToolError::ExecutionFailed(format!("failed to open background process log: {error}"))
    })?;
    let log_err = log.try_clone().map_err(|error| {
        ToolError::ExecutionFailed(format!("failed to open background process log: {error}"))
    })?;
    let child = spawn_shell(ctx, &args.command, log.into(), log_err.into())?;
    let pid = child.id();
    // Kills the group if registration fails.
    let mut group = ProcessGroupGuard::new(&child);
    process.pid = pid;
    process.log_path = log_path;
    let process = host.register(process).map_err(|error| {
        ToolError::ExecutionFailed(format!("failed to register background process: {error}"))
    })?;
    group.disarm();
    host.watch_log(&process.id);
    let (tx, mut rx) = oneshot::channel();
    bg::spawn_waiter(
        Arc::clone(&host),
        process.id.clone(),
        child,
        pid.and_then(|pid| i32::try_from(pid).ok()),
        Some(tx),
    );
    let exit = match tokio::time::timeout(INITIAL_WINDOW, &mut rx).await {
        Ok(received) => received.ok(),
        // Stop the pump from reporting from now on, but keep an exit it sent
        // just as the window closed (it then suppressed the wake-up).
        Err(_) => {
            rx.close();
            rx.try_recv().ok()
        }
    };
    let output = host
        .tail(&process.id, RESULT_TAIL_BYTES)
        .unwrap_or_default();
    let is_error = exit.is_some_and(|exit| !exit.success());
    let text = bg::background_text(&process, args.description.as_deref(), exit, &output);
    Ok(result(call_id, text, is_error))
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod shell_tests;
