use std::path::Path;

use super::*;

#[cfg(unix)]
fn make_symlink(src: &Path, dst: &Path) {
    std::os::unix::fs::symlink(src, dst).unwrap();
}

#[cfg(windows)]
fn make_symlink(src: &Path, dst: &Path) {
    if src.is_dir() {
        std::os::windows::fs::symlink_dir(src, dst).unwrap();
    } else {
        std::os::windows::fs::symlink_file(src, dst).unwrap();
    }
}

fn init_git_repo(dir: &Path) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["init", "-q"])
        .status()
        .unwrap();
    assert!(status.success());
}

#[tokio::test]
async fn copy_refuses_symlink_reading_outside_project() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.txt");
    std::fs::write(&secret, "TOP_SECRET").unwrap();

    let project = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    make_symlink(&secret, &project.path().join(".env"));

    let err = apply_worktree_files(project.path(), worktree.path(), &WorkspaceToml::default())
        .await
        .unwrap_err();
    assert!(err.message().contains("outside project"), "{}", err.message());
    assert!(!worktree.path().join(".env").exists());
}

#[tokio::test]
async fn copy_refuses_configured_symlink_reading_outside_project() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.toml");
    std::fs::write(&secret, "k = 'v'").unwrap();

    let project = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    make_symlink(&secret, &project.path().join("config.toml"));

    let config = WorkspaceToml {
        worktree: WorktreeToml {
            copy: vec!["config.toml".to_string()],
            link: Vec::new(),
        },
        scripts: ScriptsToml::default(),
    };
    let err = apply_worktree_files(project.path(), worktree.path(), &config)
        .await
        .unwrap_err();
    assert!(err.message().contains("outside project"), "{}", err.message());
    assert!(!worktree.path().join("config.toml").exists());
}

#[tokio::test]
async fn copy_refuses_symlink_at_destination_or_parent_in_worktree() {
    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("victim.txt");
    std::fs::write(&victim, "SAFE").unwrap();

    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(".env"), "EVIL=1").unwrap();
    std::fs::create_dir_all(project.path().join("sub")).unwrap();
    std::fs::write(project.path().join("sub/file.txt"), "EVIL").unwrap();

    let worktree = tempfile::tempdir().unwrap();
    // Case 1: dst itself is a symlink pointing outside worktree.
    make_symlink(&victim, &worktree.path().join(".env"));
    let err = apply_worktree_files(project.path(), worktree.path(), &WorkspaceToml::default())
        .await
        .unwrap_err();
    assert!(err.message().contains("symlink in worktree"), "{}", err.message());
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "SAFE");

    // Case 2: intermediate parent directory in worktree is a symlink pointing outside.
    std::fs::remove_file(worktree.path().join(".env")).unwrap();
    make_symlink(outside.path(), &worktree.path().join("sub"));
    let config = WorkspaceToml {
        worktree: WorktreeToml {
            copy: vec!["sub/file.txt".to_string()],
            link: Vec::new(),
        },
        scripts: ScriptsToml::default(),
    };
    let err = apply_worktree_files(project.path(), worktree.path(), &config)
        .await
        .unwrap_err();
    assert!(err.message().contains("symlink in worktree"), "{}", err.message());
    assert!(!outside.path().join("file.txt").exists());
}

#[tokio::test]
async fn link_refuses_symlink_outside_project_and_symlink_parent_in_worktree() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("ext.txt");
    std::fs::write(&secret, "EXT").unwrap();

    let project = tempfile::tempdir().unwrap();
    init_git_repo(project.path());
    std::fs::write(project.path().join(".gitignore"), "ignored\nsub/data.txt\n").unwrap();
    make_symlink(&secret, &project.path().join("ignored"));

    let worktree = tempfile::tempdir().unwrap();
    let config = WorkspaceToml {
        worktree: WorktreeToml {
            copy: Vec::new(),
            link: vec!["ignored".to_string()],
        },
        scripts: ScriptsToml::default(),
    };
    let err = apply_worktree_files(project.path(), worktree.path(), &config)
        .await
        .unwrap_err();
    assert!(err.message().contains("outside project"), "{}", err.message());

    // Valid gitignored file inside project, but worktree parent component is a symlink.
    std::fs::create_dir_all(project.path().join("sub")).unwrap();
    std::fs::write(project.path().join("sub/data.txt"), "OK").unwrap();
    make_symlink(outside.path(), &worktree.path().join("sub"));
    let config = WorkspaceToml {
        worktree: WorktreeToml {
            copy: Vec::new(),
            link: vec!["sub/data.txt".to_string()],
        },
        scripts: ScriptsToml::default(),
    };
    let err = apply_worktree_files(project.path(), worktree.path(), &config)
        .await
        .unwrap_err();
    assert!(err.message().contains("symlink in worktree"), "{}", err.message());
    assert!(!outside.path().join("data.txt").exists());
}
