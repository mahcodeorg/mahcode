//! Safe, timed, argv-only `gh` CLI subprocess runner.
//!
//! All GitHub CLI invocations in workspace/PR routes funnel through [`run_gh`] /
//! [`run_gh_with`] / [`run_gh_raw`] so environment hygiene (`GH_PROMPT_DISABLED=1`,
//! `NO_COLOR=1`, `LC_ALL=C`), timeouts, process cleanup, and output byte caps
//! are enforced uniformly.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

/// Default timeout for a single `gh` subprocess invocation (30 seconds).
pub const DEFAULT_GH_TIMEOUT: Duration = Duration::from_secs(30);

/// Default stdout byte cap (512 KiB).
pub const DEFAULT_GH_MAX_STDOUT_BYTES: usize = 512 * 1024;

/// Default stderr byte cap (64 KiB).
pub const DEFAULT_GH_MAX_STDERR_BYTES: usize = 64 * 1024;

/// Maximum number of bytes included in `stderr_tail` on error.
const STDERR_TAIL_BYTES: usize = 4096;

/// Configuration for a single [`run_gh_with`] / [`run_gh_raw`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhRunOptions {
    /// Maximum wall-clock duration before killing the `gh` process.
    pub timeout: Duration,
    /// Maximum bytes retained from stdout before setting `truncated = true`.
    pub max_stdout_bytes: usize,
    /// Maximum bytes retained from stderr before setting `truncated = true`.
    pub max_stderr_bytes: usize,
    /// Optional explicit `gh` executable path (used in tests).
    pub gh_bin: Option<PathBuf>,
}

impl Default for GhRunOptions {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_GH_TIMEOUT,
            max_stdout_bytes: DEFAULT_GH_MAX_STDOUT_BYTES,
            max_stderr_bytes: DEFAULT_GH_MAX_STDERR_BYTES,
            gh_bin: std::env::var_os("MAHCODE_GH_BIN").map(PathBuf::from),
        }
    }
}

/// Output captured from a `gh` subprocess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhOutput {
    /// Process exit code, or `None` if terminated by signal or timed out.
    pub status: Option<i32>,
    /// Captured stdout bytes (capped at `max_stdout_bytes`).
    pub stdout: Vec<u8>,
    /// Captured stderr bytes (capped at `max_stderr_bytes`).
    pub stderr: Vec<u8>,
    /// `true` if stdout or stderr exceeded its byte cap and was truncated.
    pub truncated: bool,
    /// `true` if the process was killed due to timeout.
    pub timed_out: bool,
}

impl GhOutput {
    /// Decode captured stdout as lossy UTF-8.
    pub fn stdout_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.stdout)
    }

    /// Return the trimmed tail of stderr (up to 4 KiB).
    pub fn stderr_tail(&self) -> String {
        tail_lossy(&self.stderr, STDERR_TAIL_BYTES)
    }
}

/// Structured errors from running `gh` or parsing its JSON output.
#[derive(Debug, Error)]
pub enum GhError {
    /// `gh` executable was not found on PATH (maps to HTTP 412 `gh_missing`).
    #[error("gh CLI not found on PATH")]
    Missing,

    /// `gh` is installed but not authenticated (maps to HTTP 412 `gh_unauthenticated`).
    #[error("gh CLI is not authenticated: {stderr_tail}")]
    Unauthenticated { stderr_tail: String },

    /// Failed to spawn or wait on the `gh` process.
    #[error("failed to run gh: {0}")]
    Spawn(std::io::Error),

    /// The `gh` process exceeded its configured timeout and was killed.
    #[error("gh timed out after {timeout:?}")]
    Timeout {
        timeout: Duration,
        stderr_tail: String,
    },

    /// The `gh` process exited with a non-zero status (or was killed by a signal).
    #[error("gh exited with status {status:?}: {stderr_tail}")]
    NonZeroExit {
        status: Option<i32>,
        stderr_tail: String,
    },

    /// Output from `gh` could not be parsed.
    #[error("failed to parse gh output: {0}")]
    Parse(String),
}

pub fn is_unauthenticated_stderr(stderr_tail: &str) -> bool {
    let lower = stderr_tail.to_ascii_lowercase();
    lower.contains("not logged into")
        || lower.contains("gh auth login")
        || lower.contains("no oauth token")
        || lower.contains("401 unauthorized")
        || lower.contains("authentication failed")
        || lower.contains("to authenticate, please run")
}

/// Run `gh <args…>` in `repo` with [`GhRunOptions::default()`].
pub async fn run_gh<S: AsRef<OsStr>>(repo: &Path, args: &[S]) -> Result<GhOutput, GhError> {
    run_gh_with(repo, args, &GhRunOptions::default()).await
}

/// Run `gh <args…>` in `repo` with custom `options`, returning an error on missing binary,
/// unauthenticated state, timeout, or non-zero exit.
pub async fn run_gh_with<S: AsRef<OsStr>>(
    repo: &Path,
    args: &[S],
    options: &GhRunOptions,
) -> Result<GhOutput, GhError> {
    let output = run_gh_raw(repo, args, options).await?;
    if output.timed_out {
        return Err(GhError::Timeout {
            timeout: options.timeout,
            stderr_tail: output.stderr_tail(),
        });
    }
    if output.status != Some(0) {
        let stderr_tail = output.stderr_tail();
        if is_unauthenticated_stderr(&stderr_tail) {
            return Err(GhError::Unauthenticated { stderr_tail });
        }
        return Err(GhError::NonZeroExit {
            status: output.status,
            stderr_tail,
        });
    }
    Ok(output)
}

/// Run `gh <args…>` in `repo` with custom `options`, returning [`GhOutput`] even on
/// non-zero exit or timeout. Only missing-binary / spawn I/O failures return `Err`.
pub async fn run_gh_raw<S: AsRef<OsStr>>(
    repo: &Path,
    args: &[S],
    options: &GhRunOptions,
) -> Result<GhOutput, GhError> {
    if crate::personal::lock::git::holds(repo) {
        return Err(GhError::Spawn(std::io::Error::other(
            "gh is not run in a personal bot's folder",
        )));
    }
    let bin = options
        .gh_bin
        .as_deref()
        .unwrap_or_else(|| Path::new("gh"));
    let mut cmd = Command::new(bin);
    cmd.current_dir(repo)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    crate::child_tree::prepare(&mut cmd);
    let mut child = cmd.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            GhError::Missing
        } else {
            GhError::Spawn(err)
        }
    })?;
    let tree_guard = crate::child_tree::adopt(&mut child).map_err(GhError::Spawn)?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let max_stdout = options.max_stdout_bytes;
    let max_stderr = options.max_stderr_bytes;
    let stdout_task = tokio::spawn(async move { read_capped(stdout_pipe, max_stdout).await });
    let stderr_task = tokio::spawn(async move { read_capped(stderr_pipe, max_stderr).await });

    let (status, timed_out) = tokio::select! {
        wait_res = child.wait() => {
            let exit = wait_res.map_err(GhError::Spawn)?;
            (exit.code(), false)
        }
        _ = tokio::time::sleep(options.timeout) => {
            tree_guard.kill();
            let _ = child.kill().await;
            let _ = child.wait().await;
            (None, true)
        }
    };

    let (stdout, out_trunc) = join_reader(stdout_task, timed_out).await;
    let (stderr, err_trunc) = join_reader(stderr_task, timed_out).await;

    Ok(GhOutput {
        status,
        stdout,
        stderr,
        truncated: out_trunc || err_trunc,
        timed_out,
    })
}

async fn read_capped<R: AsyncRead + Unpin>(pipe: Option<R>, max_bytes: usize) -> (Vec<u8>, bool) {
    let Some(mut reader) = pipe else {
        return (Vec::new(), false);
    };

    let mut out = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 8192];

    loop {
        match reader.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < max_bytes {
                    let remaining = max_bytes - out.len();
                    let take = n.min(remaining);
                    out.extend_from_slice(&chunk[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(_) => break,
        }
    }

    (out, truncated)
}

async fn join_reader(
    mut handle: tokio::task::JoinHandle<(Vec<u8>, bool)>,
    timed_out: bool,
) -> (Vec<u8>, bool) {
    if timed_out {
        match tokio::time::timeout(Duration::from_millis(50), &mut handle).await {
            Ok(Ok(res)) => res,
            _ => {
                handle.abort();
                (Vec::new(), false)
            }
        }
    } else {
        handle.await.unwrap_or_default()
    }
}

fn tail_lossy(bytes: &[u8], max_bytes: usize) -> String {
    let mut start = bytes.len().saturating_sub(max_bytes);
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    String::from_utf8_lossy(&bytes[start..]).trim().to_string()
}

#[cfg(test)]
#[path = "gh_runner_tests.rs"]
mod gh_runner_tests;
