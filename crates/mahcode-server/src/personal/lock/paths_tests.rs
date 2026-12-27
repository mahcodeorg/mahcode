//! Protected places reached through symlinks, as macOS's `/etc`, `/var` and
//! `/home` are.

#[cfg(unix)]
mod unix_symlinks {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::super::paths::{Protected, spellings};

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
        super::super::git::register(&real);
        assert!(super::super::git::holds(&link.join("sub").join("deeper")));
    }
}

#[test]
fn root_of_preserves_unix_root_and_windows_prefix_on_windows() {
    use std::path::{Path, PathBuf};

    assert_eq!(super::paths::root_of(Path::new("/a/b")), PathBuf::from("/"));
    #[cfg(windows)]
    {
        assert_eq!(
            super::paths::root_of(Path::new(r"C:\Users\alice\dir")),
            PathBuf::from(r"C:\")
        );
        assert_eq!(
            super::paths::root_of(Path::new(r"\\server\share\dir")),
            PathBuf::from(r"\\server\share\")
        );
    }
}

#[test]
fn protected_refusal_keeps_unix_case_sensitivity() {
    use tempfile::TempDir;

    use super::paths::Protected;

    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let upper = root.join("Ä");
    let lower = root.join("ä");
    std::fs::create_dir(&upper).unwrap();
    std::fs::create_dir(&lower).unwrap();

    let protected = Protected {
        data_dirs: vec![upper],
        ..Default::default()
    };
    #[cfg(unix)]
    assert!(protected.refusal(&lower).is_none());
    #[cfg(windows)]
    assert!(protected.refusal(&lower).is_some());
}
