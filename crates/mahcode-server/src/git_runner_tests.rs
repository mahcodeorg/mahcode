use std::path::Path;
use std::process::Command as StdCommand;
use std::time::Duration;

use tempfile::tempdir;

use crate::git_runner::{
    GitDiffNumstat, GitError, GitRunOptions, GitStatus, GitStatusFile, GitWorktreeEntry,
    WorkspaceGitSummary, git_status, git_worktree_list, parse_diff_numstat_z,
    parse_status_porcelain_v2_z, parse_worktree_list_porcelain_z, run_git,
    run_git_with, validate_repo_relative_path, workspace_git_summary,
};
#[cfg(unix)]
use crate::git_runner::run_git_raw;

fn git_available() -> bool {
    StdCommand::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn init_temp_repo() -> tempfile::TempDir {
    let dir = tempdir().expect("create tempdir");
    let run = |args: &[&str]| {
        let out = StdCommand::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-b", "main"]);
    run(&["config", "user.name", "Test User"]);
    run(&["config", "user.email", "test@example.com"]);
    std::fs::write(dir.path().join("README.md"), "hello\n").expect("write README");
    run(&["add", "README.md"]);
    run(&["commit", "-m", "initial commit"]);
    dir
}

#[test]
fn parse_status_ordinary_renamed_unmerged_untracked_ignored_and_unicode() {
    let raw = b"# branch.oid abcdef123456\0\
        # branch.head feature/ui\0\
        # branch.upstream origin/feature/ui\0\
        # branch.ab +3 -2\0\
        1 .M N... 100644 100644 100644 111 111 src/main file.rs\0\
        1 M. N... 100644 100644 100644 222 333 src/caf\xC3\xA9/r\xC3\xA9sum\xC3\xA9.rs\0\
        2 R. N... 100644 100644 100644 444 444 R100 new name.rs\0old name.rs\0\
        u UU N... 100644 100644 100644 100644 555 666 777 conflict.txt\0\
        ? untracked/file.txt\0\
        ! target/debug/app\0";

    let parsed = parse_status_porcelain_v2_z(raw).expect("parse status");
    assert_eq!(
        parsed,
        GitStatus {
            branch: Some("feature/ui".to_string()),
            upstream: Some("origin/feature/ui".to_string()),
            ahead: 3,
            behind: 2,
            files: vec![
                GitStatusFile {
                    path: "src/main file.rs".to_string(),
                    x: ".".to_string(),
                    y: "M".to_string(),
                    renamed_from: None,
                },
                GitStatusFile {
                    path: "src/café/résumé.rs".to_string(),
                    x: "M".to_string(),
                    y: ".".to_string(),
                    renamed_from: None,
                },
                GitStatusFile {
                    path: "new name.rs".to_string(),
                    x: "R".to_string(),
                    y: ".".to_string(),
                    renamed_from: Some("old name.rs".to_string()),
                },
                GitStatusFile {
                    path: "conflict.txt".to_string(),
                    x: "U".to_string(),
                    y: "U".to_string(),
                    renamed_from: None,
                },
                GitStatusFile {
                    path: "untracked/file.txt".to_string(),
                    x: "?".to_string(),
                    y: "?".to_string(),
                    renamed_from: None,
                },
                GitStatusFile {
                    path: "target/debug/app".to_string(),
                    x: "!".to_string(),
                    y: "!".to_string(),
                    renamed_from: None,
                },
            ],
        }
    );
}

#[test]
fn parse_status_detached_head_and_no_upstream() {
    let raw = b"# branch.oid 0123456789abcdef\0# branch.head (detached)\0";
    let parsed = parse_status_porcelain_v2_z(raw).expect("parse detached");
    assert_eq!(
        parsed,
        GitStatus {
            branch: None,
            upstream: None,
            ahead: 0,
            behind: 0,
            files: Vec::new(),
        }
    );
}

#[test]
fn parse_worktree_list_fixture() {
    let raw = b"worktree /repo/main\0HEAD 111111\0branch refs/heads/main\0\0\
        worktree /repo/wt-1\0HEAD 222222\0detached\0locked reason here\0\0\
        worktree /repo/bare.git\0bare\0prunable gitdir file points to non-existent location\0\0";

    let parsed = parse_worktree_list_porcelain_z(raw).expect("parse worktrees");
    assert_eq!(
        parsed,
        vec![
            GitWorktreeEntry {
                path: "/repo/main".to_string(),
                head: "111111".to_string(),
                branch: Some("main".to_string()),
                detached: false,
                bare: false,
                locked: false,
                prunable: false,
            },
            GitWorktreeEntry {
                path: "/repo/wt-1".to_string(),
                head: "222222".to_string(),
                branch: None,
                detached: true,
                bare: false,
                locked: true,
                prunable: false,
            },
            GitWorktreeEntry {
                path: "/repo/bare.git".to_string(),
                head: String::new(),
                branch: None,
                detached: false,
                bare: true,
                locked: false,
                prunable: true,
            },
        ]
    );
}

#[test]
fn validate_repo_relative_path_cases() {
    for valid in ["src/main.rs", "a", "dir/sub/file.txt", ".gitignore", "a/./b"] {
        assert_eq!(
            validate_repo_relative_path(valid).expect(valid),
            valid,
            "expected valid path: {valid}"
        );
    }

    for invalid in [
        "",
        "/etc/passwd",
        "\\windows\\system32",
        "C:\\repo\\file.rs",
        "..",
        "../secret",
        "a/../b",
        "a/..",
        "a\\..\\b",
        "a\0b",
    ] {
        let err = validate_repo_relative_path(invalid).expect_err("expected invalid_path");
        assert!(
            matches!(err, GitError::InvalidPath { .. }),
            "unexpected error for {invalid:?}: {err:?}"
        );
    }
}

#[tokio::test]
async fn integration_status_and_worktree_list() {
    if !git_available() {
        return;
    }
    let repo = init_temp_repo();
    std::fs::write(repo.path().join("README.md"), "modified\n").expect("modify README");
    std::fs::write(repo.path().join("new.txt"), "untracked\n").expect("write new.txt");

    let status = git_status(repo.path()).await.expect("git_status");
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.upstream, None);
    assert_eq!(status.files.len(), 2);

    let wt_parent = tempdir().expect("wt parent");
    let wt_path = wt_parent.path().join("wt-feature");
    run_git(
        repo.path(),
        &[
            "worktree",
            "add",
            "-b",
            "feature-wt",
            wt_path.to_str().expect("utf8 path"),
        ],
    )
    .await
    .expect("worktree add");

    let worktrees = git_worktree_list(repo.path())
        .await
        .expect("git_worktree_list");
    assert_eq!(worktrees.len(), 2);
    assert!(worktrees.iter().any(|w| w.branch.as_deref() == Some("main")));
    assert!(
        worktrees
            .iter()
            .any(|w| w.branch.as_deref() == Some("feature-wt"))
    );
}

#[tokio::test]
async fn integration_nonzero_exit_and_truncation() {
    if !git_available() {
        return;
    }
    let repo = init_temp_repo();

    let err = run_git(repo.path(), &["rev-parse", "--verify", "no-such-ref-xyz"])
        .await
        .expect_err("expected non-zero exit");
    match err {
        GitError::NonZeroExit {
            status,
            stderr_tail,
        } => {
            assert_ne!(status, Some(0));
            assert!(!stderr_tail.is_empty());
        }
        other => panic!("expected NonZeroExit, got {other:?}"),
    }

    let opts = GitRunOptions {
        timeout: Duration::from_secs(5),
        max_stdout_bytes: 8,
        max_stderr_bytes: 64,
    };
    let out = run_git_with(repo.path(), &["log", "--oneline"], &opts)
        .await
        .expect("git log capped");
    assert!(out.truncated);
    assert_eq!(out.stdout.len(), 8);
}

/// `git hash-object` on a FIFO with no writer blocks in `open` until killed, so
/// the timeout always wins. It is a single process: nothing outlives the kill.
#[cfg(unix)]
#[tokio::test]
async fn integration_timeout_kills_process() {
    use std::os::unix::fs::OpenOptionsExt;

    if !git_available() {
        return;
    }
    let repo = init_temp_repo();
    let fifo = repo.path().join("stall.fifo");
    let made = StdCommand::new("mkfifo").arg(&fifo).status().expect("mkfifo");
    assert!(made.success());
    let args = ["hash-object", "stall.fifo"];
    let opts = GitRunOptions {
        timeout: Duration::from_millis(500),
        max_stdout_bytes: 1024,
        max_stderr_bytes: 1024,
    };
    // Opening a FIFO for writing without blocking fails with ENXIO unless a
    // process is reading it, so success would mean git is still alive.
    let assert_no_reader = || {
        let err = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&fifo)
            .expect_err("git still holds the FIFO open");
        assert_eq!(err.raw_os_error(), Some(libc::ENXIO), "{err}");
    };

    let started = std::time::Instant::now();
    let out = run_git_raw(repo.path(), &args, &opts)
        .await
        .expect("run_git_raw");
    assert!(out.timed_out);
    assert_eq!(out.status, None);
    assert_no_reader();

    let err = run_git_with(repo.path(), &args, &opts)
        .await
        .expect_err("run_git_with should error on timeout");
    assert!(matches!(err, GitError::Timeout { .. }));
    assert_no_reader();
    // Two 500 ms timeouts; the margin only covers a heavily loaded machine.
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[tokio::test]
async fn integration_spawn_error_on_missing_repo_or_binary() {
    let missing = Path::new("/nonexistent-mahcode-git-repo-path-12345");
    if !git_available() {
        return;
    }
    let err = run_git(missing, &["status"])
        .await
        .expect_err("expected error on missing -C path");
    assert!(matches!(err, GitError::NonZeroExit { .. }));
}

#[test]
fn parse_diff_numstat_handles_text_binary_and_renames() {
    let raw = b"10\t2\tsrc/lib.rs\0\
        -\t-\tassets/logo.png\0\
        5\t3\t\0old/path.rs\0new/path.rs\0";
    let parsed = parse_diff_numstat_z(raw).expect("parse numstat");
    assert_eq!(
        parsed,
        GitDiffNumstat {
            insertions: 15,
            deletions: 5,
        }
    );
}

#[tokio::test]
async fn integration_workspace_git_summary_with_and_without_head() {
    if !git_available() {
        return;
    }

    // Case 1: unborn HEAD (freshly initialized repo with staged + untracked files)
    let unborn = tempdir().expect("tempdir");
    run_git(unborn.path(), &["init", "-b", "main"])
        .await
        .expect("init");
    std::fs::write(unborn.path().join("a.txt"), "one\ntwo\n").expect("write a.txt");
    run_git(unborn.path(), &["add", "a.txt"])
        .await
        .expect("add a.txt");
    std::fs::write(unborn.path().join("b.txt"), "untracked\n").expect("write b.txt");

    let summary = workspace_git_summary(unborn.path())
        .await
        .expect("summary unborn");
    assert_eq!(
        summary,
        WorkspaceGitSummary {
            branch: Some("main".to_string()),
            ahead: 0,
            behind: 0,
            dirty_files: 2,
            insertions: 2,
            deletions: 0,
        }
    );

    // Case 2: repo with HEAD commit, staged + unstaged + untracked changes
    let repo = init_temp_repo();
    std::fs::write(repo.path().join("README.md"), "line1\nline2\nline3\n").expect("modify README");
    std::fs::write(repo.path().join("extra.txt"), "new\n").expect("write extra");

    let summary = workspace_git_summary(repo.path())
        .await
        .expect("summary with HEAD");
    assert_eq!(
        summary,
        WorkspaceGitSummary {
            branch: Some("main".to_string()),
            ahead: 0,
            behind: 0,
            dirty_files: 2,
            insertions: 3,
            deletions: 1,
        }
    );
}

#[test]
fn validate_repo_relative_path_rejects_dots_and_pathspec_magic() {
    for bad in [".", "./", "./.", ".\\", ":(top)foo.txt", ":!foo.txt", ":"] {
        assert!(
            matches!(validate_repo_relative_path(bad), Err(GitError::InvalidPath { .. })),
            "expected InvalidPath for {bad:?}"
        );
    }
    assert!(validate_repo_relative_path("./a.txt").is_ok());
    assert!(validate_repo_relative_path("src/main.rs").is_ok());
}

#[test]
fn git_error_classifiers_distinguish_missing_git_and_non_repo() {
    let not_found = GitError::Spawn(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "No such file or directory",
    ));
    assert!(not_found.is_not_found());
    assert!(!not_found.is_not_a_git_repo());

    let not_repo = GitError::NonZeroExit {
        status: Some(128),
        stderr_tail: "fatal: not a git repository (or any of the parent directories): .git"
            .to_string(),
    };
    assert!(!not_repo.is_not_found());
    assert!(not_repo.is_not_a_git_repo());

    let other_err = GitError::NonZeroExit {
        status: Some(1),
        stderr_tail: "fatal: bad revision".to_string(),
    };
    assert!(!other_err.is_not_found());
    assert!(!other_err.is_not_a_git_repo());
}
