use std::process::Command;

use crate::workspace_create::{
    create_managed_worktree, generate_workspace_name, resolve_base_ref, validate_branch_name,
    validate_workspace_name,
};
use crate::workspace_remove::remove_managed_worktree;

fn init_temp_repo(dir: &std::path::Path) {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-b", "main"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Test"]);
    std::fs::write(dir.join("README.md"), "hello\n").expect("readme");
    std::fs::write(dir.join(".env"), "KEY=1\n").expect("env");
    std::fs::write(dir.join(".gitignore"), ".env\n").expect("gitignore");
    run(&["add", "README.md", ".gitignore"]);
    run(&["commit", "-m", "initial"]);
}

#[test]
fn validates_names_and_branches_and_generates_unique_slugs() {
    assert!(validate_workspace_name("calm-river").is_ok());
    assert!(validate_workspace_name("").is_err());
    assert!(validate_workspace_name("../bad").is_err());
    assert!(validate_workspace_name("-dash").is_err());

    assert!(validate_branch_name("mahcode/calm-river").is_ok());
    assert!(validate_branch_name("origin/main").is_ok());
    assert!(validate_branch_name("feature/x").is_ok());
    assert!(validate_branch_name("bad..branch").is_err());
    assert!(validate_branch_name("-opt").is_err());
    assert!(validate_branch_name("--output=/tmp/x").is_err());
    assert!(validate_branch_name("-x").is_err());
    assert!(validate_branch_name("a..b").is_err());
    assert!(validate_branch_name("a@{1}").is_err());
    assert!(validate_branch_name("a~1").is_err());
    assert!(validate_branch_name("a^").is_err());
    assert!(validate_branch_name("a:b").is_err());
    assert!(validate_branch_name("a?").is_err());
    assert!(validate_branch_name("a*").is_err());
    assert!(validate_branch_name("a[0]").is_err());
    assert!(validate_branch_name("a\\b").is_err());
    assert!(validate_branch_name("a b").is_err());
    assert!(validate_branch_name(".hidden").is_err());
    assert!(validate_branch_name("a/.hidden").is_err());
    assert!(validate_branch_name("a//b").is_err());
    assert!(validate_branch_name("a.lock").is_err());
    assert!(validate_branch_name("@").is_err());

    let taken = vec!["bright-anchor".to_string()];
    let generated = generate_workspace_name(&taken);
    assert!(generated.contains('-'));
    assert!(!taken.contains(&generated));
}

#[tokio::test]
async fn create_copies_env_and_remove_cleans_up_worktree() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    let wt = tmp.path().join("wt").join("calm-river");
    std::fs::create_dir_all(&repo).expect("mkdir repo");
    init_temp_repo(&repo);

    let base = resolve_base_ref(&repo, None, None).await.expect("base");
    assert_eq!(base, "main");

    create_managed_worktree(&repo, &wt, "mahcode/calm-river", &base, false)
        .await
        .expect("create worktree");
    assert!(wt.join("README.md").is_file());
    assert_eq!(std::fs::read_to_string(wt.join(".env")).expect("env"), "KEY=1\n");

    remove_managed_worktree(&repo, &wt, Some("mahcode/calm-river"), Some("main"), true)
        .await
        .expect("remove worktree");
    assert!(!wt.exists());
}

#[test]
fn managed_root_check_rejects_foreign_directories() {
    use crate::workspace_remove::ensure_inside_managed_root;
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let inside = data.join("worktrees").join("p1").join("calm");
    let foreign = tmp.path().join("user-project");
    let other_project = data.join("worktrees").join("p2").join("calm");
    for dir in [&inside, &foreign, &other_project] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    assert!(ensure_inside_managed_root(&data, "p1", &inside).is_ok());
    assert!(ensure_inside_managed_root(&data, "p1", &foreign).is_err());
    assert!(ensure_inside_managed_root(&data, "p1", &other_project).is_err());
    // `..` escape through the root is rejected after canonicalization.
    let escape = inside.join("..").join("..").join("..").join("..").join("user-project");
    assert!(ensure_inside_managed_root(&data, "p1", &escape).is_err());
    // The root itself is not a worktree.
    assert!(ensure_inside_managed_root(&data, "p1", &data.join("worktrees").join("p1")).is_err());
}

#[tokio::test]
async fn remove_without_owned_branch_keeps_branch() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    let wt = tmp.path().join("wt").join("keep");
    std::fs::create_dir_all(&repo).expect("mkdir repo");
    init_temp_repo(&repo);
    create_managed_worktree(&repo, &wt, "feature/mine", "main", false)
        .await
        .expect("create");
    remove_managed_worktree(&repo, &wt, None, Some("main"), true)
        .await
        .expect("remove");
    let out = Command::new("git")
        .args(["branch", "--list", "feature/mine"])
        .current_dir(&repo)
        .output()
        .expect("git");
    assert!(String::from_utf8_lossy(&out.stdout).contains("feature/mine"));
}

#[test]
fn lifecycle_err_status_maps_git_not_installed_to_412() {
    use axum::http::StatusCode;
    use crate::routes_workspaces::lifecycle_err_status;
    use crate::workspace_create::WorkspaceLifecycleError;

    let (status, code, msg) = lifecycle_err_status(&WorkspaceLifecycleError::GitNotInstalled);
    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    assert_eq!(code, "git_not_installed");
    assert!(!msg.is_empty());
}
