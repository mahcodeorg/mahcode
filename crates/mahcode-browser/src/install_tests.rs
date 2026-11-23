use std::path::Path;

use super::install::{ManifestState, browser_roots, install, manifest_json, manifest_state, uninstall};

#[test]
fn manifest_allows_only_the_mahcode_extension() {
    let manifest: serde_json::Value =
        serde_json::from_str(&manifest_json(Path::new("/usr/local/bin/mahcode"))).unwrap();
    assert_eq!(manifest["name"], "dev.mahcode.browser");
    assert_eq!(manifest["type"], "stdio");
    assert_eq!(manifest["path"], "/usr/local/bin/mahcode");
    assert_eq!(
        manifest["allowed_origins"],
        serde_json::json!(["chrome-extension://bojpmkekkpnccfmlfnmjbomceikioike/"])
    );
}

#[test]
fn install_writes_only_into_installed_browsers_and_uninstall_removes() {
    let home = tempfile::tempdir().unwrap();
    let roots = browser_roots(home.path());
    std::fs::create_dir_all(&roots[0].root).unwrap();
    let binary = Path::new("/opt/mahcode");

    let reports = install(home.path(), binary);
    assert_eq!(reports.len(), 1);
    assert!(reports[0].result.is_ok());
    assert_eq!(manifest_state(&roots[0], binary), ManifestState::Ok);
    assert_eq!(manifest_state(&roots[1], binary), ManifestState::Missing);
    assert!(matches!(manifest_state(&roots[0], Path::new("/other")), ManifestState::Stale(_)));

    assert_eq!(uninstall(home.path()), vec![roots[0].manifest_path()]);
    assert_eq!(manifest_state(&roots[0], binary), ManifestState::Missing);
}
