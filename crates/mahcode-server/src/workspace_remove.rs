//! Workspace removal lifecycle (§4.1): `git worktree remove` and optional
//! merged-branch deletion for managed workspaces.

use std::path::Path;

use crate::git_runner::{GitRunOptions, run_git, run_git_raw};
use crate::workspace_create::WorkspaceLifecycleError;

/// Build the ordered list of refs to check when deciding whether a worktree
/// branch has been merged and is safe to delete without `force`.
///
/// Includes `base_ref` (when non-empty), the local branch counterpart when
/// `base_ref` is an `origin/<branch>` remote-tracking ref, and `"HEAD"` so
/// merges into the currently checked-out local branch count even before push.
fn merge_check_targets(base_ref: Option<&str>) -> Vec<String> {
    let mut targets = Vec::new();
    let mut push_unique = |candidate: &str| {
        if !candidate.is_empty() && !targets.iter().any(|existing| existing == candidate) {
            targets.push(candidate.to_string());
        }
    };

    if let Some(base) = base_ref.map(str::trim).filter(|b| !b.is_empty()) {
        push_unique(base);
        if let Some(local) = base.strip_prefix("origin/") {
            push_unique(local);
        }
    }
    push_unique("HEAD");
    targets
}

async fn is_branch_merged_into(repo: &Path, branch: &str, base_ref: &str) -> bool {
    if crate::workspace_create::validate_branch_name(branch).is_err()
        || crate::workspace_create::validate_branch_name(base_ref).is_err()
    {
        return false;
    }
    run_git_raw(
        repo,
        &[
            "merge-base",
            "--is-ancestor",
            "--end-of-options",
            branch,
            base_ref,
        ],
        &GitRunOptions::default(),
    )
    .await
    .is_ok_and(|out| out.status == Some(0))
}

/// Require that `ws_path` (canonicalized) lies inside the managed worktrees
/// root of `project_id`, so backfilled/foreign directories are never removed.
pub fn ensure_inside_managed_root(
    data_dir: &Path,
    project_id: &str,
    ws_path: &Path,
) -> Result<(), WorkspaceLifecycleError> {
    let root = data_dir.join("worktrees").join(project_id);
    let inside = match (std::fs::canonicalize(&root), std::fs::canonicalize(ws_path)) {
        (Ok(root), Ok(path)) => path != root && path.starts_with(&root),
        // A vanished worktree directory has nothing to remove; allow only a
        // lexical match under the root so stale rows can still be cleaned up.
        // Compare against the raw root too: `ws_path` cannot be canonicalized,
        // so a symlinked data dir (macOS `/var` → `/private/var`) must still match.
        (Ok(canonical_root), Err(_)) => {
            !ws_path.components().any(|c| matches!(c, std::path::Component::ParentDir))
                && ((ws_path != canonical_root && ws_path.starts_with(&canonical_root))
                    || (ws_path != root && ws_path.starts_with(&root)))
        }
        _ => false,
    };
    if inside {
        Ok(())
    } else {
        Err(WorkspaceLifecycleError::NotManaged)
    }
}

/// Returns `true` when Git reports the directory is no longer a registered
/// working tree (e.g. after a previous delete was interrupted mid-way).
pub(crate) fn is_not_a_working_tree_error(msg: &str) -> bool {
    msg.to_ascii_lowercase().contains("is not a working tree")
}

/// Returns `true` when an I/O error indicates the directory is locked/in use on
/// Windows (`PermissionDenied`, `ERROR_ACCESS_DENIED` = 5, or
/// `ERROR_SHARING_VIOLATION` = 32).
#[cfg(any(windows, test))]
pub(crate) fn is_in_use_io_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 32))
}

/// Friendly error message when a workspace folder is held open by another
/// program or terminal.
#[cfg(windows)]
pub(crate) fn in_use_message(dir: &Path) -> String {
    format!(
        "This workspace folder is in use by another program or terminal ({}). Close it and try again.",
        dir.display()
    )
}

/// On Windows, atomically rename `dir` to a sibling probe name and back BEFORE
/// deleting any files or unregistering from Git. If any process has its CWD or
/// an open handle inside `dir` (or any subdirectory), the rename fails
/// immediately without touching a single file or Git metadata.
#[cfg(windows)]
fn probe_not_in_use(dir: &Path) -> Result<(), WorkspaceLifecycleError> {
    let Some(parent) = dir.parent() else {
        return Ok(());
    };
    let probe = parent.join(format!(".mahcode-probe-{}", uuid::Uuid::new_v4().simple()));
    if let Err(err) = std::fs::rename(dir, &probe) {
        if is_in_use_io_error(&err) {
            return Err(WorkspaceLifecycleError::InUse(in_use_message(dir)));
        }
        return Err(WorkspaceLifecycleError::Io(err));
    }
    if let Err(restore_err) = std::fs::rename(&probe, dir) {
        return Err(WorkspaceLifecycleError::Io(std::io::Error::new(
            restore_err.kind(),
            format!(
                "workspace probe succeeded but restoring '{}' from '{}' failed: {restore_err}",
                dir.display(),
                probe.display()
            ),
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn probe_not_in_use(_dir: &Path) -> Result<(), WorkspaceLifecycleError> {
    Ok(())
}

/// Remove a managed git worktree and delete its branch when merged (or `force`).
pub async fn remove_managed_worktree(
    project_path: &Path,
    worktree_path: &Path,
    branch: Option<&str>,
    base_ref: Option<&str>,
    force: bool,
) -> Result<(), WorkspaceLifecycleError> {
    if worktree_path.exists() {
        // Pre-flight check on Windows before deleting any files or touching Git.
        probe_not_in_use(worktree_path)?;

        let wt_str = worktree_path.to_string_lossy().to_string();
        let res = if force {
            run_git(project_path, &["worktree", "remove", "--force", &wt_str]).await
        } else {
            run_git(project_path, &["worktree", "remove", &wt_str]).await
        };
        if let Err(err) = res {
            let msg = err.to_string();
            if !force && msg.to_lowercase().contains("modified or untracked") {
                return Err(WorkspaceLifecycleError::Dirty(msg));
            }
            if is_not_a_working_tree_error(&msg) {
                // Recovery for an already half-deleted managed workspace:
                // prune stale Git metadata, verify the leftover folder is not
                // in use, and clean it up safely.
                let _ = run_git_raw(
                    project_path,
                    &["worktree", "prune"],
                    &GitRunOptions::default(),
                )
                .await;
                probe_not_in_use(worktree_path)?;
                if let Err(rm_err) = std::fs::remove_dir_all(worktree_path) {
                    #[cfg(windows)]
                    if is_in_use_io_error(&rm_err) {
                        return Err(WorkspaceLifecycleError::InUse(in_use_message(worktree_path)));
                    }
                    if rm_err.kind() != std::io::ErrorKind::NotFound {
                        return Err(WorkspaceLifecycleError::Io(rm_err));
                    }
                }
            } else {
                #[cfg(windows)]
                if msg.to_ascii_lowercase().contains("permission denied") {
                    return Err(WorkspaceLifecycleError::InUse(in_use_message(worktree_path)));
                }
                return Err(WorkspaceLifecycleError::Git(err));
            }
        }
    } else {
        let _ = run_git_raw(
            project_path,
            &["worktree", "prune"],
            &GitRunOptions::default(),
        )
        .await;
    }

    if let Some(branch) = branch.filter(|b| !b.is_empty()) {
        let should_delete = if force {
            true
        } else {
            let mut merged = false;
            for target in merge_check_targets(base_ref) {
                if is_branch_merged_into(project_path, branch, &target).await {
                    merged = true;
                    break;
                }
            }
            merged
        };
        if should_delete {
            let _ = run_git_raw(
                project_path,
                &["branch", "-D", branch],
                &GitRunOptions::default(),
            )
            .await;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "workspace_remove_tests.rs"]
mod tests;
