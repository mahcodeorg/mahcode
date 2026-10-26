//! Unit tests for centralized path resolution (`path.rs`).
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `path.rs`.

use super::*;

use std::path::PathBuf;
use std::fs;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-path-tests-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

// ---------------------------------------------------------------------------
// resolve_path
// ---------------------------------------------------------------------------

#[test]
fn resolve_relative_path_inside_workspace() {
    let workspace = fresh_workspace("relative");
    fs::write(workspace.join("notes.txt"), "hello\n").expect("write fixture");

    let resolved = resolve_path(&workspace, "notes.txt").expect("resolve should succeed");
    assert_eq!(resolved, fs::canonicalize(&workspace).unwrap().join("notes.txt"));
    assert!(resolved.is_absolute());
}

#[test]
fn resolve_absolute_path_inside_workspace() {
    let workspace = fresh_workspace("absolute");
    fs::write(workspace.join("notes.txt"), "hello\n").expect("write fixture");

    let abs = fs::canonicalize(&workspace).unwrap().join("notes.txt");
    let resolved = resolve_path(&workspace, &abs.to_string_lossy()).expect("resolve should succeed");
    assert_eq!(resolved, abs);
}

#[test]
fn resolve_dot_refers_to_workspace_itself() {
    let workspace = fresh_workspace("dot");
    let resolved = resolve_path(&workspace, ".").expect("resolve should succeed");
    assert_eq!(resolved, fs::canonicalize(&workspace).unwrap());
}

#[test]
fn resolve_nonexistent_file_in_existing_parent_does_not_create_it() {
    let workspace = fresh_workspace("nonexistent");
    fs::create_dir_all(workspace.join("src")).expect("create fixture dir");

    let resolved = resolve_path(&workspace, "src/new_file.rs").expect("resolve should succeed");
    assert_eq!(
        resolved,
        fs::canonicalize(workspace.join("src")).unwrap().join("new_file.rs")
    );
    assert!(!resolved.exists(), "resolve_path must not create anything on disk");
}

#[test]
fn resolve_deeply_nested_nonexistent_path() {
    let workspace = fresh_workspace("deep");
    let resolved = resolve_path(&workspace, "a/b/c/deep.txt").expect("resolve should succeed");
    assert_eq!(
        resolved,
        fs::canonicalize(&workspace).unwrap().join("a/b/c/deep.txt")
    );
    assert!(!resolved.exists());
}

#[test]
fn reject_relative_path_escaping_workspace() {
    let workspace = fresh_workspace("traversal-relative");

    let err = resolve_path(&workspace, "../outside.txt")
        .expect_err("traversal should be rejected");
    assert!(err.contains("escapes the workspace directory"));
    assert!(!std::env::temp_dir().join("outside.txt").exists());
}

#[test]
fn reject_absolute_path_outside_workspace() {
    let workspace = fresh_workspace("traversal-absolute");

    let err = resolve_path(&workspace, "/etc/passwd")
        .expect_err("absolute path outside workspace should be rejected");
    assert!(err.contains("escapes the workspace directory"));
}

#[test]
fn reject_symlink_escaping_workspace() {
    let workspace = fresh_workspace("symlink");
    let outside = std::env::temp_dir().join("mahcode-path-tests-symlink-outside.txt");
    fs::write(&outside, "secret\n").expect("write outside fixture");

    // A symlink inside the workspace pointing outside must be rejected.
    fs::symlink(&outside, workspace.join("escape")).expect("create symlink");

    let err = resolve_path(&workspace, "escape")
        .expect_err("symlink escape should be rejected");
    assert!(err.contains("escapes the workspace directory"));
}

#[test]
fn reject_nonexistent_workspace() {
    let missing = std::env::temp_dir().join("mahcode-path-tests-missing-workspace");
    let _ = fs::remove_dir_all(&missing);

    let err = resolve_path(&missing, "notes.txt")
        .expect_err("missing workspace should be rejected");
    assert!(err.contains("workspace directory is not accessible"));
}
