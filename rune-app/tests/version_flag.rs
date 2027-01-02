//! `--version` of the built program: `mahcode update` and the packages run it where there is no
//! display.

use std::path::Path;
use std::process::Command;

#[test]
fn version_needs_no_display_and_writes_nothing() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("version-flag-home");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("create an empty home");

    let out = Command::new(env!("CARGO_BIN_EXE_mahcode-app"))
        .arg("--version")
        .env_clear()
        .env("HOME", &home)
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .current_dir(&home)
        .output()
        .expect("run mahcode-app");

    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{}\n", mahcode_app::app_entry::version_line())
    );
    assert!(
        mahcode_app::app_entry::version_line().ends_with(env!("CARGO_PKG_VERSION")),
        "no version in the line"
    );
    let written = std::fs::read_dir(&home).expect("read home").count();
    assert_eq!(written, 0, "--version wrote into the home folder");
}
