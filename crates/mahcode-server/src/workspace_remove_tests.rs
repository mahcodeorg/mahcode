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

#[tokio::test]
async fn remove_refuses_dirty_worktree_without_force() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let wt = tmp.path().join("wt").join("dirty");
    let branch = "mahcode/dirty";

    create_managed_worktree(&repo, &wt, branch, "origin/main", false)
        .await
        .expect("create worktree");
    std::fs::write(wt.join("untracked.txt"), "unsaved\n").expect("write dirty file");

    let err = remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), false)
        .await
        .expect_err("dirty worktree must fail without force");
    assert!(
        matches!(err, crate::workspace_create::WorkspaceLifecycleError::Dirty(_)),
        "expected Dirty error, got: {err:?}"
    );
    assert!(wt.exists(), "dirty worktree must stay intact");
}

#[tokio::test]
async fn remove_recovers_empty_unregistered_worktree_without_force() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let leftover = tmp.path().join("wt").join("empty-leftover");
    std::fs::create_dir_all(leftover.join("nested-empty")).expect("mkdir leftover");

    // Empty leftover folder (no files): safe to remove even with force = false.
    remove_managed_worktree(&repo, &leftover, None, Some("origin/main"), false)
        .await
        .expect("empty half-deleted retry should succeed without force");
    assert!(!leftover.exists(), "empty leftover directory should be removed");
}

#[tokio::test]
async fn remove_refuses_unregistered_worktree_with_files_until_forced() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let wt = tmp.path().join("wt").join("orphaned");
    let branch = "mahcode/orphaned";

    create_managed_worktree(&repo, &wt, branch, "origin/main", false)
        .await
        .expect("create worktree");
    let unsaved = wt.join("notes.txt");
    std::fs::write(&unsaved, "important unsaved work\n").expect("write unsaved file");

    // Replace the main repo with a fresh clone/init so Git says "is not a working tree"
    // while the worktree folder and its untracked file are still intact.
    std::fs::remove_dir_all(&repo).expect("remove original repo");
    std::fs::create_dir_all(&repo).expect("recreate repo dir");
    run_git_cmd(&repo, &["init", "-b", "main"]);

    let err = remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), false)
        .await
        .expect_err("unregistered folder with files must refuse delete without force");
    assert!(
        matches!(err, crate::workspace_create::WorkspaceLifecycleError::Dirty(_)),
        "expected Dirty error, got: {err:?}"
    );
    assert!(unsaved.exists(), "unsaved file must remain intact without force");

    // Confirming force delete removes it cleanly.
    remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), true)
        .await
        .expect("force delete should remove orphaned worktree");
    assert!(!wt.exists(), "orphaned worktree should be deleted with force");
}

#[test]
fn restores_stranded_probe_folder_before_delete() {
    use super::{probe_prefix_for, restore_stranded_probe};

    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().join("my-worktree");
    let prefix = probe_prefix_for(&wt).expect("prefix");
    let hex32 = "0123456789abcdef0123456789abcdef";
    let stranded = tmp.path().join(format!("{prefix}{hex32}"));
    std::fs::create_dir_all(&stranded).expect("mkdir stranded");
    std::fs::write(stranded.join("keep.txt"), "safe").expect("write keep.txt");

    assert!(!wt.exists());
    restore_stranded_probe(&wt).expect("restore stranded probe");
    assert!(!stranded.exists(), "stranded probe should be moved back");
    assert_eq!(
        std::fs::read_to_string(wt.join("keep.txt")).expect("read restored file"),
        "safe"
    );
}

#[test]
fn restore_stranded_probe_ignores_sibling_with_shared_prefix() {
    use super::{probe_prefix_for, restore_stranded_probe};

    let tmp = tempfile::tempdir().expect("tempdir");
    let foo = tmp.path().join("foo");
    let foo_bar = tmp.path().join("foo-bar");
    let sibling_prefix = probe_prefix_for(&foo_bar).expect("sibling prefix");
    let hex32 = "fedcba9876543210fedcba9876543210";
    let sibling_probe = tmp.path().join(format!("{sibling_prefix}{hex32}"));
    std::fs::create_dir_all(&sibling_probe).expect("mkdir sibling probe");
    std::fs::write(sibling_probe.join("sibling.txt"), "leave me alone").expect("write sibling");

    restore_stranded_probe(&foo).expect("restore for foo must succeed without touching foo-bar");
    assert!(!foo.exists(), "foo must not adopt foo-bar's stranded probe");
    assert!(
        sibling_probe.join("sibling.txt").exists(),
        "sibling stranded probe must remain untouched"
    );
}

#[test]
fn detects_in_use_io_errors_and_not_working_tree_message() {
    use super::{is_in_use_io_error, is_not_a_working_tree_error};
    assert!(is_not_a_working_tree_error(
        "fatal: 'C:/wt/foo' is not a working tree"
    ));
    assert!(!is_not_a_working_tree_error("fatal: modified or untracked"));

    assert!(is_in_use_io_error(&std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        "denied"
    )));
    assert!(is_in_use_io_error(&std::io::Error::from_raw_os_error(32)));
    assert!(is_in_use_io_error(&std::io::Error::from_raw_os_error(5)));
    assert!(!is_in_use_io_error(&std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "missing"
    )));
}

#[cfg(windows)]
#[tokio::test]
async fn windows_remove_refuses_in_use_worktree_before_deleting_anything() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (repo, _origin) = init_repo_with_origin(tmp.path());
    let wt = tmp.path().join("wt").join("in-use");
    let branch = "mahcode/in-use";

    create_managed_worktree(&repo, &wt, branch, "origin/main", false)
        .await
        .expect("create worktree");
    let sentinel = wt.join("keep.txt");
    std::fs::write(&sentinel, "do not delete\n").expect("write sentinel");

    // Hold a file open inside the worktree without delete sharing.
    let _handle = std::fs::OpenOptions::new()
        .read(true)
        .open(&sentinel)
        .expect("open sentinel");

    let err = remove_managed_worktree(&repo, &wt, Some(branch), Some("origin/main"), true)
        .await
        .expect_err("in-use worktree must be refused");
    assert!(
        matches!(err, crate::workspace_create::WorkspaceLifecycleError::InUse(_)),
        "expected InUse error, got: {err:?}"
    );
    assert!(sentinel.exists(), "sentinel file must remain untouched");
    assert!(wt.join(".git").exists(), "git worktree link must remain intact");
}
