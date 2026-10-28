//! Unit tests for [`crate::daemon::PidFile`] lifecycle behavior.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `daemon.rs`.

use std::process::Command;

use super::daemon::PidFile;
use crate::ServerError;
use tempfile::TempDir;

#[test]
fn acquire_writes_current_pid_to_file() {
    let dir = TempDir::new().expect("temp directory is created");
    let path = dir.path().join("mahcode.pid");
    let pid = std::process::id();

    let _pid_file = PidFile::acquire(&path).expect("acquiring a fresh pid file succeeds");

    // The file exists while the guard is alive and holds this process's pid.
    assert!(path.exists(), "pid file is created");
    let contents = std::fs::read_to_string(&path).expect("pid file is readable");
    assert_eq!(
        contents.trim(),
        pid.to_string(),
        "pid file holds the current pid"
    );
}

#[test]
fn drop_removes_pid_file() {
    let dir = TempDir::new().expect("temp directory is created");
    let path = dir.path().join("mahcode.pid");

    {
        let _pid_file = PidFile::acquire(&path).expect("acquiring a fresh pid file succeeds");
        assert!(path.exists(), "pid file exists while the guard is alive");
    }

    assert!(
        !path.exists(),
        "pid file is removed when the guard is dropped"
    );
}

#[cfg(unix)]
#[test]
fn acquire_rejects_live_foreign_pid() {
    let dir = TempDir::new().expect("temp directory is created");
    let path = dir.path().join("mahcode.pid");

    // Spawn a genuinely alive, long-lived process whose pid we control.
    let mut child = Command::new("sleep")
        .arg("300")
        .spawn()
        .expect("sleep spawns for the already-running test");
    let child_pid = child.id();

    std::fs::write(&path, child_pid.to_string()).expect("pid file is written");

    match PidFile::acquire(&path) {
        Err(ServerError::AlreadyRunning(pid)) => {
            assert_eq!(pid, child_pid, "error reports the live pid");
        }
        other => panic!("expected AlreadyRunning, got {other:?}"),
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn acquire_overwrites_stale_dead_pid() {
    let dir = TempDir::new().expect("temp directory is created");
    let path = dir.path().join("mahcode.pid");
    let pid = std::process::id();

    // A pid this large is overwhelmingly unlikely to correspond to a live
    // process, simulating a stale pid file left by a crashed daemon.
    let stale_pid = pid.wrapping_add(1_000_000);
    std::fs::write(&path, stale_pid.to_string()).expect("pid file is written");

    let _pid_file = PidFile::acquire(&path).expect("acquiring over a stale pid succeeds");

    let contents = std::fs::read_to_string(&path).expect("pid file is readable");
    assert_eq!(
        contents.trim(),
        pid.to_string(),
        "stale pid is overwritten with ours"
    );
}

#[test]
fn daemon_config_defaults_to_persistent_data_dir_not_temp_dir() {
    let config = super::daemon::DaemonConfig::default();
    assert!(
        config.db_path.ends_with("mahcode.db"),
        "expected db_path to end with mahcode.db, got {:?}",
        config.db_path
    );
    if std::env::var_os("HOME").is_some() && std::env::var_os("MAHCODE_DATA_DIR").is_none() {
        assert!(
            config
                .db_path
                .to_string_lossy()
                .contains(".local/share/mahcode"),
            "expected persistent ~/.local/share/mahcode directory so sessions survive OS reboots, got {:?}",
            config.db_path
        );
    }
}
