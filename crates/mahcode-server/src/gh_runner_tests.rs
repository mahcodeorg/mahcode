//! Unit tests for [`crate::gh_runner`].

use tempfile::TempDir;

use super::{GhError, GhRunOptions, run_gh_raw};

#[tokio::test]
async fn gh_is_never_run_in_a_personal_bot_folder() {
    let dir = TempDir::new().unwrap();
    let sub = dir.path().join("nested");
    std::fs::create_dir(&sub).unwrap();
    crate::personal::lock::git::register(dir.path());

    let err = run_gh_raw(&sub, &["pr", "view"], &GhRunOptions::default())
        .await
        .expect_err("gh must refuse a personal bot folder");
    assert!(
        matches!(err, GhError::Spawn(_)) && err.to_string().contains("personal bot"),
        "unexpected error: {err}"
    );
}
