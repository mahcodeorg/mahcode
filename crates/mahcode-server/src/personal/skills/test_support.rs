//! Fake skill programs and a place to install them.

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::run::Limits;

pub(super) const QUICK: Limits =
    Limits { timeout: Duration::from_millis(500), grace: Duration::from_millis(300) };
pub(super) const PATIENT: Limits =
    Limits { timeout: Duration::from_secs(20), grace: Duration::from_millis(300) };

/// Write an executable shell script at `dir/name`.
pub(super) fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Prints the profile and each argument on its own line.
pub(super) const ECHO: &str = r#"printf 'profile=%s\n' "$MAHCODE_SKILL_PROFILE"
for a in "$@"; do printf 'arg=[%s]\n' "$a"; done"#;

fn alive(pid: &str) -> bool {
    // A zombie waiting to be reaped is gone for this purpose.
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| !stat.rsplit(')').next().unwrap_or_default().trim_start().starts_with('Z'))
}

/// Waits until the script wrote `count` process ids to `file`.
pub(super) async fn pids(file: &Path, count: usize) -> Vec<String> {
    for _ in 0..400 {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let found: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        if found.len() >= count {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the script did not start");
}

/// Whether all of them are gone shortly.
pub(super) async fn gone(pids: &[String]) -> bool {
    if !Path::new("/proc/self/stat").exists() {
        return true;
    }
    for _ in 0..200 {
        if pids.iter().all(|pid| !alive(pid)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

/// Starts a child of its own, notes both, and waits.
pub(super) fn sleeper(pid_file: &Path, trap: bool) -> String {
    let trap = if trap { "trap '' TERM\n" } else { "" };
    format!("{trap}sleep 30 &\necho $$ $! > '{}'\nwait", pid_file.display())
}
