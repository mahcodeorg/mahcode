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
    assert_eq!(InstallKind::detect(None, home, false, true, None), InstallKind::Release);
    // A release install inside a development container is still a release.
    assert_eq!(InstallKind::detect(None, home, true, true, None), InstallKind::Release);
    assert_eq!(InstallKind::detect(None, home, false, false, None), InstallKind::Source);
    assert_eq!(InstallKind::detect(None, image, true, false, None), InstallKind::Container);
    assert_eq!(
        InstallKind::detect(Some("container"), home, false, true, None),
        InstallKind::Container
    );
    assert_eq!(InstallKind::Release.update_command(), "mahcode update");
}

#[test]
fn a_packaged_binary_belongs_to_its_package_manager() {
    let packaged = Some(Path::new("/usr/bin/mahcode"));
    let own = Some(Path::new("/home/u/.local/bin/mahcode"));
    let deb = PackageFormat::parse("deb\n");
    assert_eq!(deb, Some(PackageFormat::Deb));
    assert_eq!(PackageFormat::parse("flatpak"), None);
    for in_container in [false, true] {
        assert_eq!(
            InstallKind::detect(None, packaged, in_container, true, deb),
            InstallKind::Package(PackageFormat::Deb)
        );
    }
    // A daemon whose file was replaced by an upgrade is still the package's.
    assert_eq!(
        InstallKind::detect(None, Some(Path::new("/usr/bin/mahcode (deleted)")), false, true, deb),
        InstallKind::Package(PackageFormat::Deb)
    );
    // The install.sh copy next to a package is still updated by `update`.
    assert_eq!(InstallKind::detect(None, own, false, true, deb), InstallKind::Release);
    assert_eq!(
        InstallKind::detect(Some("container"), packaged, false, true, deb),
        InstallKind::Container
    );
}
