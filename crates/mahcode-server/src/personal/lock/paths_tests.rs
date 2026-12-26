//! Protected places reached through symlinks, as macOS's `/etc`, `/var` and
//! `/home` are.

use std::os::unix::fs::symlink;
use std::path::PathBuf;

use tempfile::TempDir;

use super::paths::{Protected, spellings};

/// A real directory and a symlink to it, both in one temp dir.
fn linked() -> (TempDir, PathBuf, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (real, link) = (root.join("real"), root.join("link"));
    std::fs::create_dir(&real).unwrap();
    symlink(&real, &link).unwrap();
    (dir, real, link)
}

#[test]
fn a_protected_path_that_is_a_symlink_covers_where_it_leads() {
    let (_dir, real, link) = linked();
    assert_eq!(spellings(&link), [link.clone(), real.clone()]);
    assert_eq!(spellings(&link.join("lib")), [link.join("lib"), real.join("lib")]);
}

#[test]
fn a_missing_protected_folder_behind_a_symlink_is_refused() {
    let (_dir, real, link) = linked();
    let missing = link.join("someone");
    for protected in [
        Protected { home: Some(missing.clone()), ..Default::default() },
        Protected { data_dirs: vec![missing.clone()], ..Default::default() },
        Protected { bots_root: Some(missing.clone()), ..Default::default() },
    ] {
        assert!(protected.refusal(&real).is_some(), "{protected:?}");
    }
}

#[test]
fn git_is_not_run_in_a_missing_folder_reached_through_a_symlink() {
    let (_dir, real, link) = linked();
    super::git::register(&real);
    assert!(super::git::holds(&link.join("sub").join("deeper")));
}
