//! `mahcode update` with the Linux desktop app.
//!
//! 1.12.0 installed `~/.local/bin/mahcode-gui` (a WebKitGTK window) and recorded it. 2.x ships the
//! native app under the same archive, folder and file names, so that the update of an old install,
//! and of a new one, replaces it in place.

use std::path::{Path, PathBuf};

use std::os::unix::fs::PermissionsExt;

use super::unix_replace::*;
use super::*;

const ICON: &str = ".local/share/icons/hicolor/256x256/apps/mahcode.png";

/// The app as install.sh records it.
fn install_app(home: &Path, version: &str) -> PathBuf {
    let gui = home.join(".local/bin/mahcode-gui");
    script(&gui, "old-app");
    let record = home.join(".local/share/mahcode/app-install");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(
        record,
        format!(
            "path={}\nsha256={}\nversion={version}\n",
            gui.display(),
            sha(&std::fs::read(&gui).unwrap())
        ),
    )
    .unwrap();
    std::fs::create_dir_all(home.join(ICON).parent().unwrap()).unwrap();
    std::fs::write(home.join(ICON), b"old-icon").unwrap();
    gui
}

fn plan<'a>(home: &'a Path, exe: &'a Path) -> Plan<'a> {
    Plan {
        current: "1.12.0",
        exe,
        home,
        target: TARGET,
    }
}

#[tokio::test]
async fn an_install_of_1_12_0_gets_the_native_app_and_its_icon() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let gui = install_app(&home, "1.12.0");
    let files = published(&work.path().join("assets"), true);
    let installed = app::installed(&home).unwrap().unwrap();
    let release = Release { tag: "v2.0.0".into() };
    let plan = plan(&home, &exe);

    let staged = stage(&files, &plan, &release, Some(&installed)).await.unwrap();
    apply(&staged, &plan, &release).unwrap();
    drop(staged);

    assert!(read(&exe).contains("new-daemon"));
    assert!(read(&gui).contains("new-app"));
    let mode = std::fs::metadata(&gui).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
    assert_eq!(std::fs::read(home.join(ICON)).unwrap(), b"new-icon");
    let ours = app::installed(&home).unwrap().unwrap();
    assert_eq!((ours.executable.as_path(), ours.version.as_str()), (gui.as_path(), "2.0.0"));
    let left = std::fs::read_dir(home.join(".local/bin")).unwrap().count();
    assert_eq!(left, 2, "no staging files are left");
}

#[tokio::test]
async fn a_release_without_an_app_keeps_the_installed_one() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let gui = install_app(&home, "1.12.0");
    run(&home, &published(&work.path().join("assets"), false))
        .await
        .unwrap();
    assert!(read(&exe).contains("new-daemon"));
    assert!(read(&gui).contains("old-app"));
}

#[tokio::test]
async fn an_app_that_was_replaced_by_hand_is_not_ours() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    install(&home);
    let gui = install_app(&home, "1.12.0");
    script(&gui, "built-from-source");
    assert_eq!(app::installed(&home).unwrap(), None);
    run(&home, &published(&work.path().join("assets"), true))
        .await
        .unwrap();
    assert!(read(&gui).contains("built-from-source"));
    let places = app::usual_places(&home, &home.join(".local/bin"));
    assert_eq!(app::unmanaged(&places, None), Some(gui.clone()));
    assert!(app::unmanaged_notice(&gui, false).contains("package manager"));
}

#[tokio::test]
async fn a_newer_app_is_not_downgraded() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    install_app(&home, "3.0.0");
    let files = published(&work.path().join("assets"), true);
    let installed = app::installed(&home).unwrap();
    let release = Release { tag: "v2.0.0".into() };
    let staged = stage(&files, &plan(&home, &exe), &release, installed.as_ref())
        .await
        .unwrap();
    assert!(staged.binary.is_some(), "the older daemon is still updated");
    assert!(staged.app.is_none());
}

#[tokio::test]
async fn the_daemon_is_rolled_back_when_the_app_cannot_be_replaced() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    install_app(&home, "1.12.0");
    let files = published(&work.path().join("assets"), true);
    let installed = app::installed(&home).unwrap();
    let release = Release { tag: "v2.0.0".into() };
    let plan = plan(&home, &exe);
    let staged = stage(&files, &plan, &release, installed.as_ref())
        .await
        .unwrap();
    std::fs::remove_dir_all(staged.dir.join(format!("mahcode-gui-2.0.0-{TARGET}"))).unwrap();

    assert!(apply(&staged, &plan, &release).is_err());
    assert!(read(&exe).contains("old-daemon"));
    assert_eq!(app::installed(&home).unwrap().unwrap().version, "1.12.0");
}
