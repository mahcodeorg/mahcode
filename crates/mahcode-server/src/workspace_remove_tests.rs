use std::path::Path;
use std::process::Command;

use crate::workspace_create::{create_managed_worktree, validate_branch_name};
use crate::workspace_remove::{merge_check_targets, remove_managed_worktree};

fn run_git_cmd(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .expect("git");
    assert!(status.success(), "git {args:?} failed in {}", dir.display());
}

fn init_repo_with_origin(tmp: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let origin = tmp.join("origin.git");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&origin).expect("mkdir origin");
    std::fs::create_dir_all(&repo).expect("mkdir repo");

    run_git_cmd(&origin, &["init", "--bare", "-b", "main"]);
    run_git_cmd(&repo, &["init", "-b", "main"]);
    run_git_cmd(&repo, &["config", "user.email", "test@example.com"]);
    run_git_cmd(&repo, &["config", "user.name", "Test"]);
    std::fs::write(repo.join("README.md"), "hello\n").expect("readme");
    run_git_cmd(&repo, &["add", "README.md"]);
    run_git_cmd(&repo, &["commit", "-m", "initial"]);
    run_git_cmd(
        &repo,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    run_git_cmd(&repo, &["push", "-u", "origin", "main"]);
    (repo, origin)
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    let out = Command::new("git")
        .args(["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")])
        .current_dir(repo)
        .status()
        .expect("git show-ref");
    out.success()
}

#[test]
fn merge_check_targets_includes_base_local_counterpart_and_head() {
    assert!(validate_branch_name("HEAD").is_ok());

    assert_eq!(
        merge_check_targets(Some("origin/main")),
        vec!["origin/main", "main", "HEAD"]
    );
    assert_eq!(
        merge_check_targets(Some("origin/release/1.0")),
        vec!["origin/release/1.0", "release/1.0", "HEAD"]
    );
    assert_eq!(merge_check_targets(Some("main")), vec!["main", "HEAD"]);
    assert_eq!(
        merge_check_targets(Some("feature/foo")),
        vec!["feature/foo", "HEAD"]
    );
    assert_eq!(merge_check_targets(Some("HEAD")), vec!["HEAD"]);
    assert_eq!(merge_check_targets(Some("")), vec!["HEAD"]);
    assert_eq!(merge_check_targets(None), vec!["HEAD"]);
}

#[tokio::test]
async fn remove_deletes_branch_merged_into_local_main_when_origin_is_behind() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let wt = tmp.path().join("wt").join("merged-local");
    let branch = "mahcode/merged-local";

    create_managed_worktree(&repo, &wt, branch, "origin/main", false)
        .await
        .expect("create worktree");
    std::fs::write(wt.join("feature.txt"), "done\n").expect("feature");
    run_git_cmd(&wt, &["add", "feature.txt"]);
    run_git_cmd(&wt, &["commit", "-m", "add feature"]);

    // Merge into local main (HEAD) without pushing to origin/main.
    run_git_cmd(&repo, &["merge", "--no-ff", "-m", "merge feature", branch]);

    remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), false)
        .await
        .expect("remove worktree");

    assert!(!wt.exists());
    assert!(
        !branch_exists(&repo, branch),
        "branch merged into local main/HEAD should be deleted even when origin/main is behind"
    );
}

#[tokio::test]
async fn remove_preserves_unmerged_branch_when_not_forced() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let wt = tmp.path().join("wt").join("unmerged");
    let branch = "mahcode/unmerged";

    create_managed_worktree(&repo, &wt, branch, "origin/main", false)
        .await
        .expect("create worktree");
    std::fs::write(wt.join("wip.txt"), "wip\n").expect("wip");
    run_git_cmd(&wt, &["add", "wip.txt"]);
    run_git_cmd(&wt, &["commit", "-m", "wip commit"]);

    remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), false)
        .await
        .expect("remove worktree");

    assert!(!wt.exists());
    assert!(
        branch_exists(&repo, branch),
        "unmerged branch must be preserved when force is false"
    );
}

#[tokio::test]
async fn remove_deletes_unmerged_branch_when_forced() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let wt = tmp.path().join("wt").join("forced");
    let branch = "mahcode/forced";

    create_managed_worktree(&repo, &wt, branch, "origin/main", false)
        .await
        .expect("create worktree");
    std::fs::write(wt.join("wip.txt"), "wip\n").expect("wip");
    run_git_cmd(&wt, &["add", "wip.txt"]);
    run_git_cmd(&wt, &["commit", "-m", "wip commit"]);

    remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), true)
        .await
        .expect("remove worktree");

    assert!(!wt.exists());
    assert!(
        !branch_exists(&repo, branch),
        "unmerged branch should be deleted when force is true"
    );
}
