//! Safe, timed, argv-only `git` subprocess runner and path validation helpers.
//!
//! All git invocations in workspace/review routes funnel through [`run_git`] /
//! [`run_git_with`] / [`run_git_raw`] so environment hygiene
//! (`GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `LC_ALL=C`), timeouts,
//! process cleanup, and output byte caps are enforced uniformly.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

#[path = "git_porcelain.rs"]
mod git_porcelain;

pub use git_porcelain::{
    GitDiffNumstat, GitStatus, GitStatusFile, GitWorktreeEntry, WorkspaceGitSummary,
    parse_diff_numstat_z, parse_status_porcelain_v2_z, parse_worktree_list_porcelain_z,
};

/// Default timeout for a single git subprocess invocation (15 seconds).
pub const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(15);

/// Default stdout byte cap (512 KiB, matching `GIT_DIFF_MAX_BYTES`).
pub const DEFAULT_MAX_STDOUT_BYTES: usize = 512 * 1024;

/// Default stderr byte cap (64 KiB).
pub const DEFAULT_MAX_STDERR_BYTES: usize = 64 * 1024;

/// Maximum number of bytes included in `stderr_tail` on error.
const STDERR_TAIL_BYTES: usize = 4096;

/// Configuration for a single [`run_git_with`] / [`run_git_raw`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRunOptions {
    /// Maximum wall-clock duration before killing the git process.
    pub timeout: Duration,
    /// Maximum bytes retained from stdout before setting `truncated = true`.
    pub max_stdout_bytes: usize,
    /// Maximum bytes retained from stderr before setting `truncated = true`.
    pub max_stderr_bytes: usize,
}

impl Default for GitRunOptions {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_GIT_TIMEOUT,
            max_stdout_bytes: DEFAULT_MAX_STDOUT_BYTES,
            max_stderr_bytes: DEFAULT_MAX_STDERR_BYTES,
        }
    }
}

/// Output captured from a git subprocess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOutput {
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

impl GitOutput {
    /// Decode captured stdout as lossy UTF-8.
    pub fn stdout_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.stdout)
    }

    /// Decode captured stderr as lossy UTF-8.
    pub fn stderr_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.stderr)
    }

    /// Return the trimmed tail of stderr (up to 4 KiB).
    pub fn stderr_tail(&self) -> String {
        tail_lossy(&self.stderr, STDERR_TAIL_BYTES)
    }
}

/// Structured errors from running git, parsing porcelain output, or validating paths.
#[derive(Debug, Error)]
pub enum GitError {
    /// Failed to spawn or wait on the `git` process.
    #[error("failed to run git: {0}")]
    Spawn(#[from] std::io::Error),

    /// The `git` process exceeded its configured timeout and was killed.
    #[error("git timed out after {timeout:?}")]
    Timeout {
        timeout: Duration,
        stderr_tail: String,
    },

    /// The `git` process exited with a non-zero status (or was killed by a signal).
    #[error("git exited with status {status:?}: {stderr_tail}")]
    NonZeroExit {
        status: Option<i32>,
        stderr_tail: String,
    },

    /// A caller-supplied path failed repo-relative safety validation (`invalid_path`).
    #[error("invalid_path: {reason} ({path})")]
    InvalidPath { path: String, reason: &'static str },

    /// Porcelain output could not be parsed.
    #[error("failed to parse git output: {0}")]
    Parse(String),
}

impl GitError {
    /// Returns `true` when spawning `git` failed because the executable was not found.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Spawn(err) if err.kind() == std::io::ErrorKind::NotFound)
    }

    /// Returns `true` when git reported that the target folder is not inside a repository.
    pub fn is_not_a_git_repo(&self) -> bool {
        match self {
            Self::NonZeroExit { stderr_tail, .. } => {
                let lower = stderr_tail.to_ascii_lowercase();
                lower.contains("not a git repository")
            }
            _ => false,
        }
    }
}

/// Validate that `path` is a safe, non-empty, repo-relative path.
///
/// Rejects empty strings, NUL bytes, leading `/` or `\` or `:` (pathspec magic),
/// OS-absolute paths (including Windows drive prefixes), any `..` path segment,
/// and all-dot paths (such as `.` or `./`) whose normalized components are empty.
pub fn validate_repo_relative_path(path: &str) -> Result<&str, GitError> {
    if path.is_empty() {
        return Err(GitError::InvalidPath {
            path: path.to_string(),
            reason: "path must not be empty",
        });
    }
    if path.contains('\0') {
        return Err(GitError::InvalidPath {
            path: path.to_string(),
            reason: "path must not contain NUL bytes",
        });
    }
    if path.starts_with(':') {
        return Err(GitError::InvalidPath {
            path: path.to_string(),
            reason: "path must not start with ':'",
        });
    }
    let bytes = path.as_bytes();
    let has_drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if path.starts_with('/')
        || path.starts_with('\\')
        || has_drive_prefix
        || Path::new(path).is_absolute()
    {
        return Err(GitError::InvalidPath {
            path: path.to_string(),
            reason: "path must be repo-relative, not absolute",
        });
    }
    if path.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(GitError::InvalidPath {
            path: path.to_string(),
            reason: "path must not contain '..' segments",
        });
    }
    if !path
        .split(['/', '\\'])
        .any(|seg| !seg.is_empty() && seg != ".")
    {
        return Err(GitError::InvalidPath {
            path: path.to_string(),
            reason: "path must not refer to repository root",
        });
    }
    Ok(path)
}

/// Run `git -C <repo> <args…>` with [`GitRunOptions::default()`], returning an error
/// on timeout or non-zero exit.
pub async fn run_git<S: AsRef<OsStr>>(repo: &Path, args: &[S]) -> Result<GitOutput, GitError> {
    run_git_with(repo, args, &GitRunOptions::default()).await
}

/// Run `git -C <repo> <args…>` with custom `options`, returning an error on timeout
/// or non-zero exit.
pub async fn run_git_with<S: AsRef<OsStr>>(
    repo: &Path,
    args: &[S],
    options: &GitRunOptions,
) -> Result<GitOutput, GitError> {
    let output = run_git_raw(repo, args, options).await?;
    if output.timed_out {
        return Err(GitError::Timeout {
            timeout: options.timeout,
            stderr_tail: output.stderr_tail(),
        });
    }
    if output.status != Some(0) {
        return Err(GitError::NonZeroExit {
            status: output.status,
            stderr_tail: output.stderr_tail(),
        });
    }
    Ok(output)
}

/// Run `git -C <repo> <args…>` with custom `options`, returning [`GitOutput`] even
/// when the process exits non-zero or times out (only spawn/I/O failures return `Err`).
pub async fn run_git_raw<S: AsRef<OsStr>>(
    repo: &Path,
    args: &[S],
    options: &GitRunOptions,
) -> Result<GitOutput, GitError> {
    run_git_env(repo, args, options, &[]).await
}

/// [`run_git_raw`] with extra environment variables.
pub async fn run_git_env<S: AsRef<OsStr>>(
    repo: &Path,
    args: &[S],
    options: &GitRunOptions,
    envs: &[(&str, String)],
) -> Result<GitOutput, GitError> {
    if crate::personal::lock::git::holds(repo) {
        return Err(GitError::Spawn(std::io::Error::other(
            "git is not run in a personal bot's folder",
        )));
    }
    let mut cmd = Command::new("git");
    // Pin diff prefixes to `a/` / `b/`: a user's `diff.mnemonicPrefix` or
    // `diff.noprefix` would otherwise change the headers the UI parses.
    cmd.arg("-C")
        .arg(repo)
        .args(["-c", "diff.mnemonicPrefix=false", "-c", "diff.noprefix=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("LC_ALL", "C")
        .envs(envs.iter().map(|(key, value)| (*key, value.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    crate::child_tree::prepare(&mut cmd);
    let mut child = cmd.spawn().map_err(GitError::Spawn)?;
    let tree_guard = crate::child_tree::adopt(&mut child).map_err(GitError::Spawn)?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let max_stdout = options.max_stdout_bytes;
    let max_stderr = options.max_stderr_bytes;
    let stdout_task = tokio::spawn(async move { read_capped(stdout_pipe, max_stdout).await });
    let stderr_task = tokio::spawn(async move { read_capped(stderr_pipe, max_stderr).await });

    let (status, timed_out) = tokio::select! {
        wait_res = child.wait() => {
            let exit = wait_res.map_err(GitError::Spawn)?;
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

    Ok(GitOutput {
        status,
        stdout,
        stderr,
        truncated: out_trunc || err_trunc,
        timed_out,
    })
}

/// Run `git status --porcelain=v2 --branch -z` in `repo` and parse the result.
pub async fn git_status(repo: &Path) -> Result<GitStatus, GitError> {
    let output = run_git(repo, &["status", "--porcelain=v2", "--branch", "-z"]).await?;
    parse_status_porcelain_v2_z(&output.stdout)
}

/// Run `git worktree list --porcelain -z` in `repo` and parse the result.
pub async fn git_worktree_list(repo: &Path) -> Result<Vec<GitWorktreeEntry>, GitError> {
    let output = run_git(repo, &["worktree", "list", "--porcelain", "-z"]).await?;
    parse_worktree_list_porcelain_z(&output.stdout)
}

/// Compute [`WorkspaceGitSummary`] by combining `git_status` and `git diff --numstat -z HEAD`
/// (falling back to the empty tree when `HEAD` does not exist yet).
pub async fn workspace_git_summary(repo: &Path) -> Result<WorkspaceGitSummary, GitError> {
    let status = git_status(repo).await?;
    let dirty_files = status
        .files
        .iter()
        .filter(|f| f.x != "!" && f.y != "!")
        .count();

    let base_ref = match run_git(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).await {
        Ok(_) => "HEAD".to_string(),
        Err(GitError::NonZeroExit { .. }) => {
            // Unborn HEAD: diff staged/working tree against the empty tree object.
            let empty_tree = run_git(repo, &["hash-object", "-t", "tree", "/dev/null"]).await?;
            empty_tree.stdout_lossy().trim().to_string()
        }
        Err(e) => return Err(e),
    };

    let diff_out = run_git(repo, &["diff", "--numstat", "-z", &base_ref]).await?;
    let numstat = parse_diff_numstat_z(&diff_out.stdout)?;

    Ok(WorkspaceGitSummary {
        branch: status.branch,
        ahead: status.ahead,
        behind: status.behind,
        dirty_files,
        insertions: numstat.insertions,
        deletions: numstat.deletions,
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
    // Advance past any UTF-8 continuation bytes so we don't split a codepoint.
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    String::from_utf8_lossy(&bytes[start..]).trim().to_string()
}
