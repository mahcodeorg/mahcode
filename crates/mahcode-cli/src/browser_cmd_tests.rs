use clap::Parser;
use mahcode_browser::reload::{ReloadOutcome, ReloadStatus, format_reload_report};

use super::is_native_host_launch;
use crate::cli::{BrowserAction, Cli, Commands};

#[test]
fn chrome_launch_is_detected_by_the_origin_argument() {
    let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(is_native_host_launch(&args(&[
        "mahcode",
        "chrome-extension://bojpmkekkpnccfmlfnmjbomceikioike/"
    ])));
    assert!(!is_native_host_launch(&args(&["mahcode", "browser", "doctor"])));
    assert!(!is_native_host_launch(&args(&["mahcode"])));
}

#[test]
fn cli_parses_browser_reload_subcommand() {
    let cli = Cli::try_parse_from(["mahcode", "browser", "reload"]).unwrap();
    assert_eq!(
        cli.command,
        Some(Commands::Browser { action: BrowserAction::Reload })
    );
}

#[test]
fn reload_cli_output_includes_before_after_and_hints() {
    let lines = format_reload_report(&[
        ReloadOutcome {
            name: "Google Chrome".into(),
            version: "157.0.0.0".into(),
            browser_pid: Some(33509),
            user_data_dir: None,
            old_pid: 44255,
            before_version: "0.2.12".into(),
            status: ReloadStatus::Reloaded {
                after_version: "0.2.13".into(),
                new_pid: 45100,
            },
        },
        ReloadOutcome {
            name: "Google Chrome".into(),
            version: "157.0.0.0".into(),
            browser_pid: Some(33510),
            user_data_dir: None,
            old_pid: 44256,
            before_version: "0.2.11".into(),
            status: ReloadStatus::Unsupported,
        },
        ReloadOutcome {
            name: "Brave".into(),
            version: "157.0.0.0".into(),
            browser_pid: Some(33511),
            user_data_dir: None,
            old_pid: 44257,
            before_version: "0.2.12".into(),
            status: ReloadStatus::NotReconnected { timeout_secs: 15 },
        },
    ]);
    assert!(lines[0].contains("0.2.12 → 0.2.13"), "{}", lines[0]);
    assert!(lines[1].contains("does not support automatic reload"), "{}", lines[1]);
    assert!(lines[1].contains("chrome://extensions"), "{}", lines[1]);
    assert!(lines[2].contains("did not reconnect within 15s"), "{}", lines[2]);
    assert!(lines[2].contains("chrome://extensions"), "{}", lines[2]);
}
