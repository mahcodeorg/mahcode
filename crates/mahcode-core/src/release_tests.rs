use std::path::Path;

use super::*;

#[test]
fn newer_versions_compare_numerically() {
    assert!(is_newer("v1.10.0", "1.9.3"));
    assert!(is_newer("1.6.1", "1.6.0"));
    assert!(!is_newer("v1.6.0", "1.6.0"));
    assert!(!is_newer("v1.5.9", "1.6.0"));
    assert!(!is_newer("nightly", "1.6.0"));
    assert!(!is_newer("1.7", "1.6.0"));
}

#[test]
fn install_kind_picks_the_update_command() {
    let home = Some(Path::new("/home/u/.local/bin/mahcode"));
    let image = Some(Path::new("/usr/local/bin/mahcode"));
    assert_eq!(InstallKind::detect(None, home, false, true), InstallKind::Release);
    // A release install inside a development container is still a release.
    assert_eq!(InstallKind::detect(None, home, true, true), InstallKind::Release);
    assert_eq!(InstallKind::detect(None, home, false, false), InstallKind::Source);
    assert_eq!(InstallKind::detect(None, image, true, false), InstallKind::Container);
    assert_eq!(
        InstallKind::detect(Some("container"), home, false, true),
        InstallKind::Container
    );
    assert_eq!(InstallKind::Release.update_command(), "mahcode update");
}
