//! Unit tests for `mahcode server` status formatting helpers.

use std::path::PathBuf;

use super::*;

fn report(state: ServiceState, pid: Option<u32>, healthy: bool) -> StatusReport {
    StatusReport {
        label: "launchd: gui/501/dev.mahcode.daemon".to_string(),
        status: ServiceStatus {
            state,
            pid,
            detail: None,
        },
        uptime: pid.map(|_| "01:02:03".to_string()),
        binary: Some(PathBuf::from("/Users/me/.cargo/bin/mahcode")),
        health_url: "http://127.0.0.1:4040/api/health".to_string(),
        healthy,
        definition: PathBuf::from("/Users/me/Library/LaunchAgents/dev.mahcode.daemon.plist"),
        env_file: PathBuf::from("/Users/me/.config/mahcode/daemon.env"),
        logs: "/Users/me/.local/share/mahcode/logs/daemon.log".to_string(),
        bundle: None,
    }
}

#[test]
fn running_status_shows_pid_uptime_and_health() {
    let text = format_status(&report(ServiceState::Running, Some(42), true));
    assert!(text.starts_with("mahcode daemon (launchd: gui/501/dev.mahcode.daemon)\n"));
    assert!(text.contains("state:      running (pid 42, up 01:02:03)"));
    assert!(text.contains("health:     healthy (http://127.0.0.1:4040/api/health)"));
    assert!(text.contains("binary:     /Users/me/.cargo/bin/mahcode"));
    assert!(text.contains("logs:       /Users/me/.local/share/mahcode/logs/daemon.log"));
    assert!(!text.contains("note:"));
    let mut noisy = report(ServiceState::Running, Some(42), true);
    noisy.status.detail = Some("running; last exit code = (never exited)".to_string());
    assert!(!format_status(&noisy).contains("detail:"));
}

#[test]
fn stopped_and_foreign_daemon_states() {
    let mut r = report(ServiceState::Stopped, None, false);
    r.status.detail = Some("not running; last exit code = 1".to_string());
    let text = format_status(&r);
    assert!(text.contains("state:      stopped\n"));
    assert!(text.contains("detail:     not running; last exit code = 1"));
    assert!(text.contains("health:     unreachable"));

    let text = format_status(&report(ServiceState::NotInstalled, None, true));
    assert!(text.contains("state:      not installed"));
    assert!(text.contains("not managed by the service"));
}

#[test]
fn probe_host_maps_wildcards_to_loopback() {
    assert_eq!(probe_host("0.0.0.0"), "127.0.0.1");
    assert_eq!(probe_host("::"), "[::1]");
    assert_eq!(probe_host("::1"), "[::1]");
    assert_eq!(probe_host("127.0.0.1"), "127.0.0.1");
    assert_eq!(probe_host("localhost"), "localhost");
}

#[test]
fn install_hint_reflects_state_and_platform() {
    assert!(install_hint(false, true, true).contains("server start"));
    assert!(install_hint(true, false, true).contains("unchanged"));
    assert!(install_hint(true, true, true).contains("reloaded"));
    assert!(install_hint(true, true, false).contains("server restart"));
}

#[test]
fn status_shows_agent_bundle_and_signature() {
    let mut r = report(ServiceState::Running, Some(42), true);
    r.bundle = Some((
        PathBuf::from("/Users/me/Library/Application Support/mahcode/mahcode Agent.app"),
        Some("dev.mahcode.agent, signed by mahcode Local Signing".to_string()),
    ));
    let text = format_status(&r);
    assert!(
        text.contains(
            "bundle:     /Users/me/Library/Application Support/mahcode/mahcode Agent.app"
        )
    );
    assert!(text.contains("signature:  dev.mahcode.agent, signed by mahcode Local Signing"));
    assert!(!format_status(&report(ServiceState::Running, Some(42), true)).contains("bundle:"));
}
