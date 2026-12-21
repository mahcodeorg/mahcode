//! Workspace removal lifecycle (§4.1): `git worktree remove` and optional
//! merged-branch deletion for managed workspaces.

use std::path::Path;

use crate::git_runner::{GitRunOptions, run_git, run_git_raw};
use crate::workspace_create::WorkspaceLifecycleError;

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
        } else if let Some(base) = base_ref.filter(|b| !b.is_empty()) {
            is_branch_merged_into(project_path, branch, base).await
        } else {
            false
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
