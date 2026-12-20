use std::path::Path;
use std::process::Command;

use rusqlite::params;

use crate::db::Database;
use crate::db_workspaces::WorkspaceKind;
use crate::workspace_discovery::{
    reconcile_external_worktrees, reconcile_external_worktrees_cached,
};

fn open_test_db() -> Database {
    Database::open_in_memory().expect("open in-memory db")
}

fn seed_project(db: &Database, id: &str, path: &Path) {
    let path_str = path.to_str().expect("utf8 path");
    let conn = db.lock();
    conn.execute(
        "INSERT INTO projects (id, path, name, created_at) VALUES (?1, ?2, ?3, 1700000000)",
        params![id, path_str, id],
    )
    .expect("seed project");
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed in {dir:?}");
}

fn init_temp_repo(dir: &Path) {
    run_git(dir, &["init", "-b", "main"]);
    run_git(dir, &["config", "user.email", "test@example.com"]);
    run_git(dir, &["config", "user.name", "Test"]);
    std::fs::write(dir.join("README.md"), "hello\n").expect("write readme");
    run_git(dir, &["add", "README.md"]);
    run_git(dir, &["commit", "-m", "initial"]);
}

#[tokio::test]
async fn discovers_external_worktree_and_is_idempotent() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    let ext_wt = tmp.path().join("ext-feature");
    std::fs::create_dir_all(&repo).expect("mkdir repo");
    init_temp_repo(&repo);

    run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-b",
            "feature/ext",
            ext_wt.to_str().expect("utf8"),
            "HEAD",
        ],
    );

    let db = open_test_db();
    seed_project(&db, "p1", &repo);

    let first = reconcile_external_worktrees(&db, "p1", &repo)
        .await
        .expect("first discovery");
    assert_eq!(first.added_external, 1);
    assert_eq!(first.existing, 1);

    let rows = db.list_workspaces("p1", true, true).expect("list");
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.kind == WorkspaceKind::Primary));
    let ext = rows
        .iter()
        .find(|r| r.kind == WorkspaceKind::External)
        .expect("external row");
    assert_eq!(ext.name, "ext-feature");

    let second = reconcile_external_worktrees(&db, "p1", &repo)
        .await
        .expect("second discovery");
    assert_eq!(second.added_external, 0);
    assert_eq!(second.existing, 2);

    let rows_after = db.list_workspaces("p1", true, true).expect("list after");
    assert_eq!(rows_after.len(), 2);
}

#[tokio::test]
async fn disambiguates_duplicate_worktree_basenames() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    let wt1 = tmp.path().join("a").join("shared-name");
    let wt2 = tmp.path().join("b").join("shared-name");
    std::fs::create_dir_all(&repo).expect("mkdir repo");
    std::fs::create_dir_all(wt1.parent().unwrap()).expect("mkdir a");
    std::fs::create_dir_all(wt2.parent().unwrap()).expect("mkdir b");
    init_temp_repo(&repo);

    run_git(
        &repo,
        &["worktree", "add", "-b", "br1", wt1.to_str().unwrap(), "HEAD"],
    );
    run_git(
        &repo,
        &["worktree", "add", "-b", "br2", wt2.to_str().unwrap(), "HEAD"],
    );

    let db = open_test_db();
    seed_project(&db, "p1", &repo);

    let res = reconcile_external_worktrees(&db, "p1", &repo)
        .await
        .expect("discovery");
    assert_eq!(res.added_external, 2);

    let mut ext_names: Vec<String> = db
        .list_workspaces("p1", true, true)
        .expect("list")
        .into_iter()
        .filter(|r| r.kind == WorkspaceKind::External)
        .map(|r| r.name)
        .collect();
    ext_names.sort();
    assert_eq!(ext_names, vec!["shared-name", "shared-name-2"]);
}

#[tokio::test]
async fn non_git_directory_returns_zero_without_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let plain_dir = tmp.path().join("not-a-repo");
    std::fs::create_dir_all(&plain_dir).expect("mkdir plain");

    let db = open_test_db();
    seed_project(&db, "p1", &plain_dir);

    let res = reconcile_external_worktrees(&db, "p1", &plain_dir)
        .await
        .expect("non-git should succeed");
    assert_eq!(res.added_external, 0);
    assert_eq!(res.existing, 0);
}

#[tokio::test]
async fn cached_reconcile_skips_second_scan_within_ttl() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    let ext1 = tmp.path().join("ext-one");
    let ext2 = tmp.path().join("ext-two");
    std::fs::create_dir_all(&repo).expect("mkdir repo");
    init_temp_repo(&repo);

    run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-b",
            "feature/one",
            ext1.to_str().expect("utf8"),
            "HEAD",
        ],
    );

    let project_id = "p-discovery-cache-ttl-test";
    let db = open_test_db();
    seed_project(&db, project_id, &repo);

    let first = reconcile_external_worktrees_cached(&db, project_id, &repo)
        .await
        .expect("first cached discovery");
    assert_eq!(first.added_external, 1);
    assert_eq!(first.existing, 1);

    run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-b",
            "feature/two",
            ext2.to_str().expect("utf8"),
            "HEAD",
        ],
    );

    let second = reconcile_external_worktrees_cached(&db, project_id, &repo)
        .await
        .expect("second cached discovery");
    assert_eq!(second.added_external, 0);
    assert_eq!(second.existing, 0);

    let rows = db.list_workspaces(project_id, true, true).expect("list");
    assert_eq!(rows.len(), 2);
}
