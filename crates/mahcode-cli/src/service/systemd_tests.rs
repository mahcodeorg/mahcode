//! Unit tests for the systemd unit renderer, `systemctl show` parsing and
//! systemctl call sequences.

use std::path::Path;

use super::*;
use crate::service::tests::{FakeRunner, fail, ok, spec};

#[test]
fn unit_renders_exec_restart_and_env_file() {
    let unit = render_unit(
        &spec(Path::new("/home/me")),
        Path::new("/home/me/.config/mahcode/daemon.env"),
    );
    assert!(
        unit.contains("ExecStart=/home/me/.cargo/bin/mahcode serve --port 4040 --host 127.0.0.1\n")
    );
    assert!(unit.contains("Restart=on-failure\n"));
    assert!(unit.contains("EnvironmentFile=-/home/me/.config/mahcode/daemon.env\n"));
    assert!(unit.contains("Environment=PATH=/opt/homebrew/bin:"));
    assert!(unit.contains("WantedBy=default.target"));
}

#[test]
fn unit_quotes_paths_with_spaces() {
    let mut s = spec(Path::new("/home/me"));
    s.binary = "/opt/my apps/mahcode".into();
    let unit = render_unit(&s, Path::new("/e"));
    assert!(unit.contains("ExecStart=\"/opt/my apps/mahcode\" serve"));
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Systemd::new(&runner, "/u".into(), "/e".into());
    assert_eq!(mgr.parse_binary(&unit), Some("/opt/my apps/mahcode".into()));
}

#[test]
fn parse_binary_respects_escaped_quotes_and_backslashes() {
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Systemd::new(&runner, "/u".into(), "/e".into());
    let unit = "[Service]\nExecStart=\"/opt/a\\\"b\\\\c/mahcode\" serve --port 4040\n";
    assert_eq!(
        mgr.parse_binary(unit),
        Some(PathBuf::from("/opt/a\"b\\c/mahcode"))
    );
}

#[test]
fn show_parsing_maps_states() {
    let running =
        parse_show("LoadState=loaded\nActiveState=active\nSubState=running\nMainPID=77\n");
    assert_eq!(running.state, ServiceState::Running);
    assert_eq!(running.pid, Some(77));
    let stopped = parse_show("LoadState=loaded\nActiveState=inactive\nSubState=dead\nMainPID=0\n");
    assert_eq!(stopped.state, ServiceState::Stopped);
    assert_eq!(stopped.pid, None);
    assert_eq!(stopped.detail.as_deref(), Some("inactive (dead)"));
    assert_eq!(
        parse_show("LoadState=not-found\n").state,
        ServiceState::NotInstalled
    );
}

#[test]
fn start_reloads_enables_and_starts() {
    let dir = tempfile::tempdir().unwrap();
    let unit = dir.path().join(UNIT);
    std::fs::write(&unit, "x").unwrap();
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Systemd::new(&runner, unit, "/e".into());
    mgr.start(true).unwrap();
    let calls: Vec<String> = runner
        .calls()
        .into_iter()
        .filter(|c| !c.contains("show-environment"))
        .collect();
    assert_eq!(
        calls,
        vec![
            "systemctl --user daemon-reload",
            "systemctl --user enable mahcode.service",
            "systemctl --user start mahcode.service"
        ]
    );
}

#[test]
fn missing_systemd_gives_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let unit = dir.path().join(UNIT);
    std::fs::write(&unit, "x").unwrap();
    let runner = FakeRunner::new(|_, _| fail(1));
    let mgr = Systemd::new(&runner, unit, "/e".into());
    let err = mgr.start(false).unwrap_err().to_string();
    assert!(
        err.contains("systemd user session is not available"),
        "{err}"
    );
}

#[test]
fn status_without_unit_is_not_installed_without_calling_systemctl() {
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Systemd::new(&runner, "/nonexistent/mahcode.service".into(), "/e".into());
    assert_eq!(mgr.status().unwrap().state, ServiceState::NotInstalled);
    assert!(runner.calls().is_empty());
}

#[test]
fn log_command_uses_journalctl() {
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Systemd::new(&runner, "/u".into(), "/e".into());
    let (program, args) = mgr.log_command(Path::new("/ignored"), 20, true);
    assert_eq!(program, "journalctl");
    assert_eq!(
        args,
        vec!["--user", "-u", "mahcode.service", "-n", "20", "-f"]
    );
}
