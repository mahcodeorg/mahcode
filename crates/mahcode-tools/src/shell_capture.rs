//! Output capture for the foreground `shell` tool.
//!
//! [`wait_for_child`] drains a child's stdout/stderr into a caller-owned
//! [`Capture`] until the command exits, is cancelled, times out, or (when a
//! drain grace is given) its leader exits while descendants still hold the
//! pipes. Because the buffers live outside the future, output captured so
//! far survives every outcome — a timed-out command can be promoted to a
//! background process without losing what it already printed.

use std::process::ExitStatus;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::time::Instant;

use mahcode_core::ToolContext;

const IDLE_POLL_INTERVAL_MS: u64 = 10;
const READ_BUFFER_SIZE: usize = 8192;

/// Output and exit state collected while a foreground command runs.
#[derive(Debug)]
pub(crate) struct Capture {
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) stdout_open: bool,
    pub(crate) stderr_open: bool,
    /// Leader exit status once reaped.
    pub(crate) exit_status: Option<ExitStatus>,
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            stdout: Vec::new(),
            stderr: Vec::new(),
            stdout_open: true,
            stderr_open: true,
            exit_status: None,
        }
    }
}

impl Capture {
    /// stdout followed by stderr.
    pub(crate) fn combined(&self) -> Vec<u8> {
        let mut combined = Vec::with_capacity(self.stdout.len() + self.stderr.len());
        combined.extend_from_slice(&self.stdout);
        combined.extend_from_slice(&self.stderr);
        combined
    }
}

/// Why [`wait_for_child`] returned.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WaitOutcome {
    /// The leader exited and both pipes reached EOF.
    Exited,
    /// The leader exited but descendants still hold a pipe after the drain
    /// grace (only reported when a grace was supplied).
    LeaderExitedPipesOpen,
    /// The deadline passed first.
    TimedOut,
    /// Cancellation was requested; the caller must kill and reap the child.
    Cancelled,
}

/// Drains `stdout`/`stderr` into `cap` until one of the [`WaitOutcome`]s.
/// The child is only borrowed, so the caller can kill, reap or hand it off
/// afterwards.
pub(crate) async fn wait_for_child(
    ctx: &ToolContext,
    child: &mut Child,
    stdout: &mut ChildStdout,
    stderr: &mut ChildStderr,
    cap: &mut Capture,
    deadline: Instant,
    drain_grace: Option<Duration>,
) -> Result<WaitOutcome, std::io::Error> {
    let mut out_temp = [0u8; READ_BUFFER_SIZE];
    let mut err_temp = [0u8; READ_BUFFER_SIZE];
    let mut leader_exit_at: Option<Instant> = None;

    loop {
        if ctx.is_cancelled() {
            return Ok(WaitOutcome::Cancelled);
        }

        // Reap the leader once it exits, but keep draining until both pipes
        // reach EOF (a backgrounded descendant may still hold them).
        if cap.exit_status.is_none() {
            cap.exit_status = child.try_wait()?;
            if cap.exit_status.is_some() {
                leader_exit_at = Some(Instant::now());
            }
        }
        if cap.exit_status.is_some() && !cap.stdout_open && !cap.stderr_open {
            return Ok(WaitOutcome::Exited);
        }
        if let (Some(grace), Some(at)) = (drain_grace, leader_exit_at)
            && at.elapsed() >= grace
        {
            return Ok(WaitOutcome::LeaderExitedPipesOpen);
        }
        if Instant::now() >= deadline {
            return Ok(WaitOutcome::TimedOut);
        }

        // The idle tick bounds how long a blocked pipe read can delay
        // noticing cancellation, the deadline or the leader's exit. Pipe
        // reads are cancel-safe.
        tokio::select! {
            biased;
            n = stdout.read(&mut out_temp), if cap.stdout_open => {
                match n? {
                    0 => cap.stdout_open = false,
                    n => cap.stdout.extend_from_slice(&out_temp[..n]),
                }
            }
            n = stderr.read(&mut err_temp), if cap.stderr_open => {
                match n? {
                    0 => cap.stderr_open = false,
                    n => cap.stderr.extend_from_slice(&err_temp[..n]),
                }
            }
            () = tokio::time::sleep(Duration::from_millis(IDLE_POLL_INTERVAL_MS)) => {}
        }
    }
}

/// Lossy text of `bytes`, keeping the first `max` bytes.
pub(crate) fn head_text(bytes: &[u8], max: usize) -> String {
    if bytes.len() > max {
        let truncated = String::from_utf8_lossy(&bytes[..max]);
        format!("{truncated}\n... [output truncated]")
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Lossy text of `bytes`, keeping the last `max` bytes.
pub(crate) fn tail_text(bytes: &[u8], max: usize) -> String {
    if bytes.len() > max {
        let truncated = String::from_utf8_lossy(&bytes[bytes.len() - max..]);
        format!("[... earlier output truncated]\n{truncated}")
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Tool output for a command whose leader exited (`status`).
pub(crate) fn exited_output(cap: &Capture, status: ExitStatus, max: usize) -> String {
    let text = head_text(&cap.combined(), max);
    // Non-zero exit codes with empty output still need a clear indicator.
    if !status.success() && text.trim().is_empty() {
        return match status.code() {
            Some(code) => format!("Command exited with code {code} and produced no output"),
            None => "Command was terminated by a signal and produced no output".to_string(),
        };
    }
    text
}
