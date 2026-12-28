//! Workspace creation lifecycle (§4.1): name generation, base ref resolution,
//! `git worktree add` (with rollback on failure), `.env`/`local.env` and
//! `.mahcode/workspace.toml` copy/link handling.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::git_runner::{GitError, GitRunOptions, run_git, run_git_raw, validate_repo_relative_path};

const ADJECTIVES: &[&str] = &[
    "bright", "calm", "clear", "crisp", "fair", "fast", "kind", "neat",
    "quiet", "sharp", "soft", "steady", "swift", "warm", "wise", "bold",
];

const NOUNS: &[&str] = &[
    "anchor", "brook", "cedar", "cloud", "delta", "ember", "field", "harbor",
    "meadow", "oak", "path", "pine", "ridge", "river", "spark", "trail",
];

#[derive(Debug, Default, Deserialize)]
pub struct WorkspaceToml {
    #[serde(default)]
    pub worktree: WorktreeToml,
    #[serde(default)]
    pub scripts: ScriptsToml,
}

#[derive(Debug, Default, Deserialize)]
pub struct WorktreeToml {
    #[serde(default)]
    pub copy: Vec<String>,
    #[serde(default)]
    pub link: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ScriptsToml {
    #[serde(default)]
    pub setup: Option<String>,
    #[serde(default)]
    pub archive: Option<String>,
}

#[derive(Debug)]
pub enum WorkspaceLifecycleError {
    InvalidName(String),
    InvalidBranch(String),
    InvalidPath(String),
    NotGit,
    GitNotInstalled,
    NotManaged,
    BranchExists(String),
    Dirty(String),
    InUse(String),
    Git(GitError),
    Io(std::io::Error),
}

impl From<GitError> for WorkspaceLifecycleError {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}

impl From<std::io::Error> for WorkspaceLifecycleError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl WorkspaceLifecycleError {
    pub fn message(&self) -> String {
        match self {
            Self::InvalidName(m)
            | Self::InvalidBranch(m)
            | Self::InvalidPath(m)
            | Self::Dirty(m)
            | Self::InUse(m) => m.clone(),
            Self::NotGit => "This folder is not a Git repository.".to_string(),
            Self::GitNotInstalled => "Git is not installed on this machine.".to_string(),
            Self::NotManaged => "only managed workspaces can be deleted".to_string(),
            Self::BranchExists(b) => format!("branch already exists: {b}"),
            Self::Git(e) => e.to_string(),
            Self::Io(e) => e.to_string(),
        }
    }
}

/// Validate a workspace slug (`[a-z0-9][a-z0-9_-]*`, max 64 chars).
pub fn validate_workspace_name(name: &str) -> Result<&str, WorkspaceLifecycleError> {
    if name.is_empty() || name.len() > 64 {
        return Err(WorkspaceLifecycleError::InvalidName(
            "workspace name must be 1..=64 characters".to_string(),
        ));
    }
    let bytes = name.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err(WorkspaceLifecycleError::InvalidName(
            "workspace name must start with a letter or digit".to_string(),
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
    {
        return Err(WorkspaceLifecycleError::InvalidName(
            "workspace name may contain only ASCII letters, digits, '-' and '_'".to_string(),
        ));
    }
    Ok(name)
}

/// Validate a git branch or ref name per `git check-ref-format` rules, allowing
/// remote-qualified refs like `origin/main` while rejecting option injection,
/// ranges (`..`), reflog syntax (`@{`), and invalid characters.
pub fn validate_branch_name(branch: &str) -> Result<&str, WorkspaceLifecycleError> {
    let invalid_char = branch.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    });
    if branch.is_empty()
        || branch.len() > 200
        || branch == "@"
        || branch.starts_with('-')
        || branch.starts_with('/')
        || branch.ends_with('/')
        || branch.starts_with('.')
        || branch.ends_with('.')
        || branch.contains("//")
        || branch.contains("/.")
        || branch.contains("..")
        || branch.contains("@{")
        || branch.ends_with(".lock")
        || branch.contains(".lock/")
        || invalid_char
    {
        return Err(WorkspaceLifecycleError::InvalidBranch(format!(
            "invalid branch name: {branch}"
        )));
    }
    Ok(branch)
}

/// Pick a deterministic-friendly `<adjective>-<noun>` slug not present in `taken`.
pub fn generate_workspace_name(taken: &[String]) -> String {
    let seed = uuid::Uuid::new_v4().as_u128();
    let total = (ADJECTIVES.len() * NOUNS.len()) as u128;
    for offset in 0..total {
        let idx = ((seed + offset) % total) as usize;
        let adj = ADJECTIVES[idx / NOUNS.len()];
        let noun = NOUNS[idx % NOUNS.len()];
        let candidate = format!("{adj}-{noun}");
        if !taken.iter().any(|t| t == &candidate) {
            return candidate;
        }
    }
    format!("ws-{}", &uuid::Uuid::new_v4().to_string()[..8])
}

/// Parse optional `.mahcode/workspace.toml` from `project_path`.
pub fn load_workspace_toml(project_path: &Path) -> WorkspaceToml {
    let path = project_path.join(".mahcode").join("workspace.toml");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return WorkspaceToml::default();
    };
    toml::from_str(&raw).unwrap_or_default()
}

/// Resolve the managed worktree directory for `(data_dir, project_id, name)`.
pub fn managed_worktree_path(data_dir: &Path, project_id: &str, name: &str) -> PathBuf {
    data_dir.join("worktrees").join(project_id).join(name)
}

/// Return true if `repo` is inside a git working tree.
pub async fn is_git_repo(repo: &Path) -> bool {
    matches!(check_git_repo(repo).await, Ok(true))
}

/// Check whether `repo` is inside a git working tree, surfacing missing `git`.
async fn check_git_repo(repo: &Path) -> Result<bool, GitError> {
    let out = run_git_raw(
        repo,
        &["rev-parse", "--is-inside-work-tree"],
        &GitRunOptions {
            timeout: Duration::from_secs(5),
            ..GitRunOptions::default()
        },
    )
    .await?;
    Ok(out.status == Some(0) && out.stdout_lossy().trim() == "true")
}

/// [`is_git_repo`] for synchronous callers (prompt notes built per turn).
pub fn is_git_repo_blocking(repo: &Path) -> bool {
    std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"true")
}

/// Resolve base ref: request -> project -> `origin/HEAD` -> current branch -> `HEAD`.
pub async fn resolve_base_ref(
    repo: &Path,
    request_base: Option<&str>,
    project_base: Option<&str>,
) -> Result<String, WorkspaceLifecycleError> {
    if let Some(base) = request_base.map(str::trim).filter(|s| !s.is_empty()) {
        validate_branch_name(base)?;
        return Ok(base.to_string());
    }
    if let Some(base) = project_base.map(str::trim).filter(|s| !s.is_empty()) {
        validate_branch_name(base)?;
        return Ok(base.to_string());
    }
    if let Ok(out) = run_git(repo, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]).await {
        let trimmed = out.stdout_lossy().trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }
    if let Ok(out) = run_git(repo, &["symbolic-ref", "--short", "HEAD"]).await {
        let trimmed = out.stdout_lossy().trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }
    Ok("HEAD".to_string())
}

async fn branch_exists(repo: &Path, branch: &str) -> bool {
    run_git_raw(
        repo,
        &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")],
        &GitRunOptions::default(),
    )
    .await
    .is_ok_and(|out| out.status == Some(0))
}

async fn is_gitignored(repo: &Path, rel: &str) -> bool {
    run_git_raw(repo, &["check-ignore", "-q", rel], &GitRunOptions::default())
        .await
        .is_ok_and(|out| out.status == Some(0))
}

/// Resolve `src` relative to the canonical `project_root`, refusing symlinks
/// that escape `project_root` (including broken symlinks).
fn resolve_src_within(
    project_root: &Path,
    src: &Path,
    valid: &str,
) -> Result<Option<PathBuf>, WorkspaceLifecycleError> {
    let meta = match std::fs::symlink_metadata(src) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(WorkspaceLifecycleError::Io(err)),
    };
    let canon = match src.canonicalize() {
        Ok(canon) => canon,
        Err(err) => {
            if meta.file_type().is_symlink() {
                return Err(WorkspaceLifecycleError::InvalidPath(format!(
                    "refusing to follow broken symlink: {valid}"
                )));
            }
            return Err(WorkspaceLifecycleError::Io(err));
        }
    };
    if !mahcode_core::platform::path_is_within(&canon, project_root) {
        return Err(WorkspaceLifecycleError::InvalidPath(format!(
            "refusing to read path outside project: {valid}"
        )));
    }
    Ok(Some(canon))
}

/// Ensure neither `dst` nor any intermediate parent component inside
/// `worktree_path` is a symlink.
fn ensure_no_symlink_in_worktree(
    worktree_path: &Path,
    valid: &str,
) -> Result<PathBuf, WorkspaceLifecycleError> {
    let mut cur = worktree_path.to_path_buf();
    for component in Path::new(valid).components() {
        cur.push(component);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(WorkspaceLifecycleError::InvalidPath(format!(
                    "refusing to write through symlink in worktree: {valid}"
                )));
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(WorkspaceLifecycleError::Io(err)),
        }
    }
    Ok(cur)
}

/// Copy `.env`, `local.env`, and `[worktree].copy`, and symlink gitignored `[worktree].link`.
pub async fn apply_worktree_files(
    project_path: &Path,
    worktree_path: &Path,
    config: &WorkspaceToml,
) -> Result<(), WorkspaceLifecycleError> {
    let project_root = project_path.canonicalize()?;
    let mut copy_paths = vec![".env".to_string(), "local.env".to_string()];
    for p in &config.worktree.copy {
        if !copy_paths.contains(p) {
            copy_paths.push(p.clone());
        }
    }

    for rel in &copy_paths {
        let valid = validate_repo_relative_path(rel)
            .map_err(|e| WorkspaceLifecycleError::InvalidPath(e.to_string()))?;
        let src = project_path.join(valid);
        let Some(canon_src) = resolve_src_within(&project_root, &src, valid)? else {
            continue;
        };
        if !canon_src.is_file() {
            continue;
        }
        let dst = ensure_no_symlink_in_worktree(worktree_path, valid)?;
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&canon_src, &dst)?;
    }

    for rel in &config.worktree.link {
        let valid = validate_repo_relative_path(rel)
            .map_err(|e| WorkspaceLifecycleError::InvalidPath(e.to_string()))?;
        let src = project_path.join(valid);
        let Some(canon_src) = resolve_src_within(&project_root, &src, valid)? else {
            continue;
        };
        if !canon_src.exists() {
            continue;
        }
        let dst = ensure_no_symlink_in_worktree(worktree_path, valid)?;
        if dst.exists() {
            continue;
        }
        if !is_gitignored(project_path, valid).await {
            return Err(WorkspaceLifecycleError::InvalidPath(format!(
                "refusing to symlink tracked/unignored path: {valid}"
            )));
        }
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&canon_src, &dst)?;
        #[cfg(windows)]
        {
            if canon_src.is_dir() {
                std::os::windows::fs::symlink_dir(&canon_src, &dst)?;
            } else {
                std::os::windows::fs::symlink_file(&canon_src, &dst)?;
            }
        }
    }
    Ok(())
}

/// Create a managed git worktree with rollback if branch creation partially succeeds.
pub async fn create_managed_worktree(
    project_path: &Path,
    worktree_path: &Path,
    branch: &str,
    base_ref: &str,
    existing_branch: bool,
) -> Result<(), WorkspaceLifecycleError> {
    match check_git_repo(project_path).await {
        Ok(true) => {}
        Ok(false) => return Err(WorkspaceLifecycleError::NotGit),
        Err(err) if err.is_not_found() => return Err(WorkspaceLifecycleError::GitNotInstalled),
        Err(err) => return Err(WorkspaceLifecycleError::Git(err)),
    }
    validate_branch_name(branch)?;
    validate_branch_name(base_ref)?;

    if !existing_branch && branch_exists(project_path, branch).await {
        return Err(WorkspaceLifecycleError::BranchExists(branch.to_string()));
    }

    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let wt_str = worktree_path.to_string_lossy().to_string();
    let result = if existing_branch {
        run_git(project_path, &["worktree", "add", &wt_str, branch]).await
    } else {
        let base_commit = format!("{base_ref}^{{commit}}");
        run_git(
            project_path,
            &["rev-parse", "--verify", "--end-of-options", &base_commit],
        )
        .await?;
        run_git(
            project_path,
            &["worktree", "add", "--no-track", "-b", branch, &wt_str, &base_commit],
        )
        .await
    };

    if let Err(err) = result {
        // Best-effort rollback of a partially created worktree or branch.
        let _ = run_git_raw(
            project_path,
            &["worktree", "remove", "--force", &wt_str],
            &GitRunOptions::default(),
        )
        .await;
        if !existing_branch {
            let _ = run_git_raw(
                project_path,
                &["branch", "-D", branch],
                &GitRunOptions::default(),
            )
            .await;
        }
        return Err(WorkspaceLifecycleError::Git(err));
    }

    let config = load_workspace_toml(project_path);
    apply_worktree_files(project_path, worktree_path, &config).await?;
    Ok(())
}

#[cfg(test)]
#[path = "workspace_create_tests.rs"]
mod tests;
