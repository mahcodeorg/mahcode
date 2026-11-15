//! OpenCode-equivalent `shell` tool.
//!
//! Executes a shell command inside the caller's workspace directory,
//! captures stdout and stderr, supports configurable timeouts, and guards
//! against unbounded output.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncReadExt;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::{ScrubSensitiveEnv, ToolResult};

use crate::process_group::ProcessGroupGuard;

// ---------------------------------------------------------------------------
// ShellArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`ShellTool`].
#[derive(Debug, Deserialize)]
pub struct ShellArgs {
    /// The shell command to execute.
    pub command: String,
    /// Timeout in milliseconds before terminating the command. Defaults to
    /// [`DEFAULT_TIMEOUT_MS`] (30 seconds).
    pub timeout_ms: Option<u64>,
}

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const MAX_OUTPUT_BYTES: usize = 100_000;
const IDLE_POLL_INTERVAL_MS: u64 = 10;
const READ_BUFFER_SIZE: usize = 8192;

// ---------------------------------------------------------------------------
// ShellTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `shell` tool.
///
/// Executes `command` with `sh -c` inside the tool context's workspace
/// directory, capturing stdout and stderr. Execution is bounded by a
/// configurable timeout (default 30 seconds) and can be cancelled through
/// [`ToolContext::cancellation_flag`]. Combined output is truncated at
/// [`MAX_OUTPUT_BYTES`] bytes.
///
/// On unix the command leads its own process group. Cancellation and
/// timeout send `SIGTERM` then (after a short grace) `SIGKILL` to the whole
/// group; dropping the execute future (turn cancelled by the runner) sends
/// `SIGKILL` to the group immediately. A command that exits normally leaves
/// detached background processes running.
#[derive(Debug, Default, Clone, Copy)]
pub struct ShellTool;

impl AsyncTool for ShellTool {
    fn name(&self) -> &str {
        "shell"
    }

    fn description(&self) -> &str {
        "Executes a command in the shell within the workspace directory. Captures stdout and stderr, supports configurable timeouts, and guards against unbounded output."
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
                    "description": "Timeout in milliseconds before terminating the command. Defaults to 30000 (30 seconds)."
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

            let timeout = args.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);

            let mut command = tokio::process::Command::new("sh");
            // Lead a fresh process group so cancellation can kill every
            // descendant (pipelines, `&` jobs, `sleep`), not just `sh`.
            #[cfg(unix)]
            command.process_group(0);
            let mut child = command
                .scrub_sensitive_env()
                .env(mahcode_core::env_scrub::TOOL_PROCESS_ENV, "1")
                .arg("-c")
                .arg(&args.command)
                .current_dir(&ctx.workspace_dir)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| {
                    ToolError::ExecutionFailed(format!("failed to spawn shell command: {e}"))
                })?;
            // Declared after `child` so it drops first: if the turn is
            // cancelled and this future is dropped, the group is SIGKILLed
            // while the unreaped leader still pins the pgid.
            let mut group = ProcessGroupGuard::new(&child);

            let mut stdout = child.stdout.take().ok_or_else(|| {
                ToolError::ExecutionFailed("failed to capture stdout pipe".to_string())
            })?;
            let mut stderr = child.stderr.take().ok_or_else(|| {
                ToolError::ExecutionFailed("failed to capture stderr pipe".to_string())
            })?;

            let outcome = tokio::time::timeout(
                Duration::from_millis(timeout),
                wait_for_child(ctx, &mut child, &mut stdout, &mut stderr),
            )
            .await;

            match outcome {
                Ok(Ok(WaitOutcome::Exited(output))) => {
                    // Normal exit: leave the group alone. The pipes are
                    // already drained to EOF, so any surviving member has
                    // deliberately detached its stdio (e.g. a daemon started
                    // with `nohup cmd >/dev/null 2>&1 &`) and is kept.
                    group.disarm();
                    let status = output.status;
                    let mut combined: Vec<u8> = Vec::new();
                    combined.extend_from_slice(&output.stdout);
                    combined.extend_from_slice(&output.stderr);

                    let mut output_text = if combined.len() > MAX_OUTPUT_BYTES {
                        let truncated = String::from_utf8_lossy(&combined[..MAX_OUTPUT_BYTES]);
                        format!("{truncated}\n... [output truncated]")
                    } else {
                        String::from_utf8_lossy(&combined).to_string()
                    };

                    // Non-zero exit codes with empty output still need a clear
                    // indicator of what went wrong.
                    if !status.success() && output_text.trim().is_empty() {
                        output_text = match status.code() {
                            Some(code) => {
                                format!("Command exited with code {code} and produced no output")
                            }
                            None => "Command was terminated by a signal and produced no output"
                                .to_string(),
                        }
                    };

                    Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: output_text,
                        is_error: !status.success(),
                    })
                }
                Ok(Ok(WaitOutcome::Cancelled)) => {
                    // The child is still running; terminate its whole
                    // process group and reap it.
                    group.terminate(&mut child).await;
                    Err(ToolError::Cancelled)
                }
                Ok(Err(e)) => {
                    group.terminate(&mut child).await;
                    Err(ToolError::ExecutionFailed(format!(
                        "failed to wait for shell command: {e}"
                    )))
                }
                Err(_elapsed) => {
                    // Timeout: terminate the whole process group and reap the
                    // leader so nothing lingers, then report the timeout.
                    group.terminate(&mut child).await;
                    Ok(ToolResult {
                        call_id: call_id.to_string(),
                        is_error: true,
                        output: format!("Command timed out after {timeout}ms"),
                    })
                }
            }
        })
    }
}

/// Terminal outcome of waiting for the child process.
enum WaitOutcome {
    /// The process exited with the given captured output.
    Exited(std::process::Output),
    /// Cancellation was requested; the caller must still kill and reap the child.
    Cancelled,
}

/// Waits for `child` to exit while capturing its stdout and stderr pipes,
/// until either the process exits or cancellation is requested. The child
/// handle is only borrowed here (never moved), so the caller can kill and
/// reap it on either exit path.
async fn wait_for_child(
    ctx: &ToolContext,
    child: &mut tokio::process::Child,
    stdout: &mut tokio::process::ChildStdout,
    stderr: &mut tokio::process::ChildStderr,
) -> Result<WaitOutcome, std::io::Error> {
    let mut out_buf = Vec::new();
    let mut err_buf = Vec::new();
    let mut stdout_open = true;
    let mut stderr_open = true;
    let mut out_temp = [0u8; READ_BUFFER_SIZE];
    let mut err_temp = [0u8; READ_BUFFER_SIZE];
    let mut exit_status = None;

    loop {
        // Honor cooperative cancellation between select iterations.
        if ctx.is_cancelled() {
            return Ok(WaitOutcome::Cancelled);
        }

        // Reap the leader once it exits, but keep draining until both pipes
        // reach EOF (a backgrounded descendant may still hold them) so that
        // cancellation stays responsive during the drain too.
        if exit_status.is_none() {
            exit_status = child.try_wait()?;
        }
        if let Some(status) = exit_status
            && !stdout_open
            && !stderr_open
        {
            return Ok(WaitOutcome::Exited(std::process::Output {
                status,
                stdout: out_buf,
                stderr: err_buf,
            }));
        }

        // The idle tick bounds how long a blocked pipe read (e.g. a
        // long-running grandchild holding stdout) can delay noticing
        // cancellation or the leader's exit. Pipe reads are cancel-safe.
        tokio::select! {
            biased;
            n = stdout.read(&mut out_temp), if stdout_open => {
                match n? {
                    0 => stdout_open = false,
                    n => out_buf.extend_from_slice(&out_temp[..n]),
                }
            }
            n = stderr.read(&mut err_temp), if stderr_open => {
                match n? {
                    0 => stderr_open = false,
                    n => err_buf.extend_from_slice(&err_temp[..n]),
                }
            }
            () = tokio::time::sleep(Duration::from_millis(IDLE_POLL_INTERVAL_MS)) => {}
        }
    }
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod shell_tests;
