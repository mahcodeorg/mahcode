//! Unit tests for [`crate::daemon::PidFile`] lifecycle behavior.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `daemon.rs`.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::process::Command;

use super::daemon::{PidFile, validate_chatgpt_bind_host};
#[cfg(unix)]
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
    #[cfg(windows)]
    if std::env::var_os("MAHCODE_DATA_DIR").is_none() {
        let dir = config.db_path.parent().unwrap();
        assert!(dir.ends_with("AppData/Local/mahcode"), "{dir:?}");
    }
    if cfg!(unix) && std::env::var_os("HOME").is_some() && std::env::var_os("MAHCODE_DATA_DIR").is_none() {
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

fn configured_chatgpt_model() -> BTreeMap<String, crate::routes::ConfiguredModel> {
    BTreeMap::from([(
        "chatgpt/account-model".into(),
        crate::routes::ConfiguredModel {
            name: Some("Configured model".into()),
            context_window_tokens: None,
            vision: None,
        },
    )])
}

#[test]
fn chatgpt_model_allows_default_and_explicit_loopback_hosts() {
    let models = configured_chatgpt_model();
    let config = super::daemon::DaemonConfig::default();
    assert_eq!(config.host, "127.0.0.1");
    assert!(validate_chatgpt_bind_host(&config.host, &models).is_ok());
    assert!(validate_chatgpt_bind_host("127.0.0.1", &models).is_ok());
    assert!(validate_chatgpt_bind_host("::1", &models).is_ok());
}

#[test]
fn chatgpt_model_rejects_wildcard_and_non_loopback_hosts() {
    let models = configured_chatgpt_model();
    for host in ["0.0.0.0", "192.0.2.10", "localhost"] {
        let error = validate_chatgpt_bind_host(host, &models).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("require the daemon bind host to be a loopback IP")
        );
    }
}

#[test]
fn non_chatgpt_models_do_not_restrict_bind_host() {
    let models = BTreeMap::from([(
        "openai/custom".into(),
        crate::routes::ConfiguredModel {
            name: None,
            context_window_tokens: None,
            vision: None,
        },
    )]);
    assert!(validate_chatgpt_bind_host("0.0.0.0", &models).is_ok());
}

#[tokio::test]
async fn daemon_start_rejects_non_loopback_chatgpt_configuration_before_storage() {
    let dir = TempDir::new().expect("temp directory is created");
    let config = super::daemon::DaemonConfig {
        host: "0.0.0.0".into(),
        port: 4040,
        pid_file: dir.path().join("daemon.pid"),
        db_path: dir.path().join("daemon.db"),
        transcripts_dir: dir.path().join("transcripts"),
        models: configured_chatgpt_model(),
        default_model: Some("chatgpt/account-model".into()),
        default_model_is_builtin: false,
        max_provider_retries: 10,
        api_token: None,
        allowed_origins: Default::default(),
        browser: Default::default(),
    };
    let error = super::daemon::start_server(config, None, None, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("loopback IP"));
    assert!(!dir.path().join("daemon.pid").exists());
    assert!(!dir.path().join("daemon.db").exists());
}

#[tokio::test]
async fn daemon_start_rejects_remote_bind_without_api_token_before_storage() {
    let dir = TempDir::new().expect("temp directory is created");
    let config = super::daemon::DaemonConfig {
        host: "0.0.0.0".into(),
        port: 4040,
        pid_file: dir.path().join("daemon.pid"),
        db_path: dir.path().join("daemon.db"),
        transcripts_dir: dir.path().join("transcripts"),
        models: BTreeMap::new(),
        default_model: None,
        default_model_is_builtin: false,
        max_provider_retries: 10,
        api_token: None,
        allowed_origins: Default::default(),
        browser: Default::default(),
    };
    let error = super::daemon::start_server(config, None, None, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("MAHCODE_API_TOKEN"));
    assert!(!dir.path().join("daemon.pid").exists());
    assert!(!dir.path().join("daemon.db").exists());
}

#[tokio::test]
async fn bind_error_reports_friendly_message_when_port_is_in_use() {
    let first = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = first.local_addr().expect("local addr");
    let err = tokio::net::TcpListener::bind(addr)
        .await
        .expect_err("second bind must fail with AddrInUse");
    let mapped = super::daemon::map_bind_error(addr, err);
    let msg = mapped.to_string();
    assert!(
        msg.contains(&format!("Port {} is already in use", addr.port())),
        "unexpected bind error message: {msg}"
    );
    assert!(
        msg.contains("likely already running"),
        "unexpected bind error message: {msg}"
    );
}
