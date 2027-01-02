//! Pure parsers for NUL-delimited (`-z`) git porcelain outputs.
//!
//! Covers `git status --porcelain=v2 --branch -z` and
//! `git worktree list --porcelain -z`.

use serde::{Deserialize, Serialize};

use crate::git_runner::GitError;

/// Parsed result of `git status --porcelain=v2 --branch -z`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    /// Current branch name, or `None` when HEAD is detached (or unborn with no head).
    pub branch: Option<String>,
    /// Configured upstream tracking branch, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// Commits ahead of upstream.
    pub ahead: u32,
    /// Commits behind upstream.
    pub behind: u32,
    /// Changed, unmerged, untracked, or ignored files reported by git.
    pub files: Vec<GitStatusFile>,
}

/// A single file entry from `git status --porcelain=v2 --branch -z`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusFile {
    /// Repo-relative path.
    pub path: String,
    /// Index status code (`'.'` means unchanged, `'?'` untracked, `'!'` ignored).
    pub x: String,
    /// Worktree status code (`'.'` means unchanged, `'?'` untracked, `'!'` ignored).
    pub y: String,
    /// Original repo-relative path for renamed/copied entries (`2`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renamed_from: Option<String>,
}

/// A single worktree entry from `git worktree list --porcelain -z`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitWorktreeEntry {
    /// Absolute filesystem path to the worktree root.
    pub path: String,
    /// Checked-out commit OID (or `(bare)` / zero OID if unborn).
    pub head: String,
    /// Short branch name (with `refs/heads/` stripped), or `None` if detached/bare.
    pub branch: Option<String>,
    /// Whether the worktree has a detached HEAD.
    pub detached: bool,
    /// Whether this is a bare repository worktree.
    pub bare: bool,
    /// Whether the worktree is locked.
    pub locked: bool,
    /// Whether the worktree is prunable.
    pub prunable: bool,
}

/// Aggregated line counts from `git diff --numstat -z`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffNumstat {
    pub insertions: u64,
    pub deletions: u64,
}

/// Live git summary matching `WorkspaceGitSummary` in `frontend/src/api/workspaces.ts` (tag v1.12.0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitSummary {
    /// Current branch, `None` when HEAD is detached.
    pub branch: Option<String>,
    /// Commits ahead of upstream (0 when there is no upstream).
    pub ahead: u32,
    /// Commits behind upstream (0 when there is no upstream).
    pub behind: u32,
    /// Count of changed paths (staged + unstaged + untracked).
    pub dirty_files: usize,
    /// Lines added across the working tree vs HEAD.
    pub insertions: u64,
    /// Lines removed across the working tree vs HEAD.
    pub deletions: u64,
}

/// Parse `git status --porcelain=v2 --branch -z` output.
pub fn parse_status_porcelain_v2_z(raw: &[u8]) -> Result<GitStatus, GitError> {
    let mut status = GitStatus {
        branch: None,
        upstream: None,
        ahead: 0,
        behind: 0,
        files: Vec::new(),
    };

    let mut records = raw.split(|&b| b == 0).peekable();
    while let Some(rec) = records.next() {
        if rec.is_empty() {
            continue;
        }
        let line = std::str::from_utf8(rec)
            .map_err(|e| GitError::Parse(format!("non-utf8 status record: {e}")))?;

        if let Some(rest) = line.strip_prefix("# ") {
            parse_branch_header(rest, &mut status);
            continue;
        }

        if let Some(rest) = line.strip_prefix("1 ") {
            // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
            let parts: Vec<&str> = rest.splitn(8, ' ').collect();
            if parts.len() < 8 {
                return Err(GitError::Parse(format!(
                    "malformed ordinary status entry: {line}"
                )));
            }
            let (x, y) = split_xy(parts[0], line)?;
            status.files.push(GitStatusFile {
                path: parts[7].to_string(),
                x,
                y,
                renamed_from: None,
            });
        } else if let Some(rest) = line.strip_prefix("2 ") {
            // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>\0<origPath>
            let parts: Vec<&str> = rest.splitn(9, ' ').collect();
            if parts.len() < 9 {
                return Err(GitError::Parse(format!(
                    "malformed rename status entry: {line}"
                )));
            }
            let (x, y) = split_xy(parts[0], line)?;
            let orig_bytes = records.next().ok_or_else(|| {
                GitError::Parse(format!("missing origPath after rename entry: {line}"))
            })?;
            let orig_path = std::str::from_utf8(orig_bytes)
                .map_err(|e| GitError::Parse(format!("non-utf8 origPath: {e}")))?;
            status.files.push(GitStatusFile {
                path: parts[8].to_string(),
                x,
                y,
                renamed_from: Some(orig_path.to_string()),
            });
        } else if let Some(rest) = line.strip_prefix("u ") {
            // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
            let parts: Vec<&str> = rest.splitn(10, ' ').collect();
            if parts.len() < 10 {
                return Err(GitError::Parse(format!(
                    "malformed unmerged status entry: {line}"
                )));
            }
            let (x, y) = split_xy(parts[0], line)?;
            status.files.push(GitStatusFile {
                path: parts[9].to_string(),
                x,
                y,
                renamed_from: None,
            });
        } else if let Some(path) = line.strip_prefix("? ") {
            status.files.push(GitStatusFile {
                path: path.to_string(),
                x: "?".to_string(),
                y: "?".to_string(),
                renamed_from: None,
            });
        } else if let Some(path) = line.strip_prefix("! ") {
            status.files.push(GitStatusFile {
                path: path.to_string(),
                x: "!".to_string(),
                y: "!".to_string(),
                renamed_from: None,
            });
        } else {
            return Err(GitError::Parse(format!(
                "unknown porcelain v2 status record: {line}"
            )));
        }
    }

    Ok(status)
}

fn parse_branch_header(header: &str, status: &mut GitStatus) {
    if let Some(head) = header.strip_prefix("branch.head ") {
        if head != "(detached)" && !head.is_empty() {
            status.branch = Some(head.to_string());
        } else {
            status.branch = None;
        }
    } else if let Some(upstream) = header.strip_prefix("branch.upstream ") {
        if !upstream.is_empty() {
            status.upstream = Some(upstream.to_string());
        }
    } else if let Some(ab) = header.strip_prefix("branch.ab ") {
        for token in ab.split_whitespace() {
            if let Some(ahead) = token.strip_prefix('+') {
                if let Ok(n) = ahead.parse::<u32>() {
                    status.ahead = n;
                }
            } else if let Some(behind) = token.strip_prefix('-')
                && let Ok(n) = behind.parse::<u32>()
            {
                status.behind = n;
            }
        }
    }
}

fn split_xy(xy: &str, full_line: &str) -> Result<(String, String), GitError> {
    let mut chars = xy.chars();
    let x = chars
        .next()
        .ok_or_else(|| GitError::Parse(format!("missing X status in: {full_line}")))?;
    let y = chars
        .next()
        .ok_or_else(|| GitError::Parse(format!("missing Y status in: {full_line}")))?;
    Ok((x.to_string(), y.to_string()))
}

/// Parse `git worktree list --porcelain -z` output.
pub fn parse_worktree_list_porcelain_z(raw: &[u8]) -> Result<Vec<GitWorktreeEntry>, GitError> {
    let mut entries = Vec::new();
    let mut current: Option<GitWorktreeEntry> = None;

    for rec in raw.split(|&b| b == 0) {
        if rec.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }

        let line = std::str::from_utf8(rec)
            .map_err(|e| GitError::Parse(format!("non-utf8 worktree record: {e}")))?;

        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(prev) = current.take() {
                entries.push(prev);
            }
            current = Some(GitWorktreeEntry {
                path: path.to_string(),
                head: String::new(),
                branch: None,
                detached: false,
                bare: false,
                locked: false,
                prunable: false,
            });
            continue;
        }

        let entry = current.as_mut().ok_or_else(|| {
            GitError::Parse(format!("worktree attribute before 'worktree' line: {line}"))
        })?;

        if let Some(head) = line.strip_prefix("HEAD ") {
            entry.head = head.to_string();
        } else if let Some(branch) = line.strip_prefix("branch ") {
            let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
            entry.branch = Some(short.to_string());
        } else if line == "detached" {
            entry.detached = true;
            entry.branch = None;
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "locked" || line.starts_with("locked ") {
            entry.locked = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
        }
    }

    if let Some(entry) = current.take() {
        entries.push(entry);
    }

    Ok(entries)
}

/// Parse `git diff --numstat -z` output, counting binary `-` entries as 0 lines.
pub fn parse_diff_numstat_z(raw: &[u8]) -> Result<GitDiffNumstat, GitError> {
    let mut totals = GitDiffNumstat::default();
    let mut records = raw.split(|&b| b == 0);

    while let Some(rec) = records.next() {
        if rec.is_empty() {
            continue;
        }
        let line = std::str::from_utf8(rec)
            .map_err(|e| GitError::Parse(format!("non-utf8 numstat record: {e}")))?;

        let mut cols = line.splitn(3, '\t');
        let added_str = cols
            .next()
            .ok_or_else(|| GitError::Parse(format!("malformed numstat record: {line}")))?;
        let deleted_str = cols
            .next()
            .ok_or_else(|| GitError::Parse(format!("malformed numstat record: {line}")))?;
        let path_part = cols
            .next()
            .ok_or_else(|| GitError::Parse(format!("malformed numstat record: {line}")))?;

        // Rename/copy in `-z` mode emits `<add>\t<del>\t\0<orig>\0<new>\0`.
        if path_part.is_empty() {
            let _ = records.next();
            let _ = records.next();
        }

        let added = parse_numstat_count(added_str, line)?;
        let deleted = parse_numstat_count(deleted_str, line)?;
        totals.insertions = totals.insertions.saturating_add(added);
        totals.deletions = totals.deletions.saturating_add(deleted);
    }

    Ok(totals)
}

fn parse_numstat_count(val: &str, full_line: &str) -> Result<u64, GitError> {
    if val == "-" {
        Ok(0)
    } else {
        val.parse::<u64>()
            .map_err(|_| GitError::Parse(format!("invalid numstat count '{val}' in: {full_line}")))
    }
}
