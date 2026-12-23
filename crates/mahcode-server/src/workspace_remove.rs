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

/// Remove a managed git worktree and delete its branch when merged (or `force`).
pub async fn remove_managed_worktree(
    project_path: &Path,
    worktree_path: &Path,
    branch: Option<&str>,
    base_ref: Option<&str>,
    force: bool,
) -> Result<(), WorkspaceLifecycleError> {
    if worktree_path.exists() {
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
            return Err(WorkspaceLifecycleError::Git(err));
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
