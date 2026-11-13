//! Unit tests for the launchd plist renderer, `launchctl print` parsing and
//! the launchctl call sequences (via a fake runner).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use crate::service::tests::{FakeRunner, fail, ok, spec};

const PRINT_RUNNING: &str = "gui/501/dev.mahcode.daemon = {
\tactive count = 1
\tpath = /Users/me/Library/LaunchAgents/dev.mahcode.daemon.plist
\ttype = LaunchAgent
\tstate = running

\tprogram = /Users/me/.cargo/bin/mahcode
\tenvironment = {
\t\tstate = nested-should-be-ignored
\t}
\tpid = 4321
\tlast exit code = (never exited)
}
";

const PRINT_EXITED: &str = "gui/501/dev.mahcode.daemon = {
\tstate = not running
\tlast exit code = 1
}
";

#[test]
fn plist_contains_required_keys_and_escapes_xml() {
    let home = Path::new("/Users/me & co");
    let mut s = spec(home);
    s.env.push(("WEIRD".to_string(), "<a&b>\"'".to_string()));
    let plist = render_plist(&s);
    assert!(plist.contains("<string>dev.mahcode.daemon</string>"));
    assert!(plist.contains("<string>/Users/me &amp; co/.cargo/bin/mahcode</string>"));
    assert!(plist.contains(
        "<string>serve</string>\n\t\t<string>--port</string>\n\t\t<string>4040</string>"
    ));
    assert!(plist.contains("<key>SuccessfulExit</key>\n\t\t<false/>"));
    assert!(plist.contains("<key>ThrottleInterval</key>\n\t<integer>5</integer>"));
    assert!(plist.contains("<key>ProcessType</key>\n\t<string>Interactive</string>"));
    assert!(plist.contains("<key>RunAtLoad</key>\n\t<true/>"));
    assert!(
        plist.contains("<string>/Users/me &amp; co/.local/share/mahcode/logs/daemon.log</string>")
    );
    assert!(
        plist
            .contains("<key>MAHCODE_ALLOWED_ORIGINS</key>\n\t\t<string>mahcode-app://app</string>")
    );
    assert!(plist.contains("<string>&lt;a&amp;b&gt;&quot;&apos;</string>"));
    assert!(plist.contains("<key>PATH</key>"));
    assert!(plist.contains("<key>HOME</key>\n\t\t<string>/Users/me &amp; co</string>"));
}

#[test]
fn parse_binary_round_trips_escaped_path() {
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Launchd::new(&runner, 501, "/tmp/x.plist".into());
    let s = spec(Path::new("/Users/a&b"));
    let plist = render_plist(&s);
    assert_eq!(mgr.parse_binary(&plist), Some(s.binary));
}

#[test]
fn print_parsing_reads_top_level_state_and_pid() {
    let info = parse_print(PRINT_RUNNING);
    assert_eq!(info.state.as_deref(), Some("running"));
    assert_eq!(info.pid, Some(4321));
    let status = status_from_print(&info);
    assert_eq!(status.state, ServiceState::Running);
    assert_eq!(status.pid, Some(4321));

    let status = status_from_print(&parse_print(PRINT_EXITED));
    assert_eq!(status.state, ServiceState::Stopped);
    assert_eq!(status.pid, None);
    assert_eq!(
        status.detail.as_deref(),
        Some("not running; last exit code = 1")
    );
}

#[test]
fn status_distinguishes_not_loaded_from_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let plist = dir.path().join("dev.mahcode.daemon.plist");
    let runner = FakeRunner::new(|_, _| fail(113));
    let mgr = Launchd::new(&runner, 501, plist.clone());
    assert_eq!(mgr.status().unwrap().state, ServiceState::NotInstalled);
    std::fs::write(&plist, "x").unwrap();
    assert_eq!(mgr.status().unwrap().state, ServiceState::Stopped);
    assert_eq!(
        runner.calls()[0],
        "launchctl print gui/501/dev.mahcode.daemon"
    );
}

/// Simulates launchd: `print` succeeds only while loaded.
fn simulated(loaded: Arc<AtomicBool>, running: bool) -> FakeRunner {
    FakeRunner::new(move |_, args| match args[0] {
        "print" if loaded.load(Ordering::SeqCst) => {
            ok(if running { PRINT_RUNNING } else { PRINT_EXITED })
        }
        "print" => fail(113),
        "bootstrap" => {
            loaded.store(true, Ordering::SeqCst);
            ok("")
        }
        "bootout" => {
            loaded.store(false, Ordering::SeqCst);
            ok("")
        }
        _ => ok(""),
    })
}

fn verbs(runner: &FakeRunner) -> Vec<String> {
    runner
        .calls()
        .into_iter()
        .filter(|c| !c.starts_with("launchctl print"))
        .collect()
}

#[test]
fn start_bootstraps_when_not_loaded() {
    let runner = simulated(Arc::new(AtomicBool::new(false)), true);
    let mgr = Launchd::new(&runner, 501, "/p.plist".into());
    mgr.start(false).unwrap();
    assert_eq!(
        verbs(&runner),
        vec![
            "launchctl enable gui/501/dev.mahcode.daemon",
            "launchctl bootstrap gui/501 /p.plist"
        ]
    );
}

#[test]
fn start_kickstarts_loaded_but_stopped_job_and_reloads_on_change() {
    let runner = simulated(Arc::new(AtomicBool::new(true)), false);
    let mgr = Launchd::new(&runner, 501, "/p.plist".into());
    mgr.start(false).unwrap();
    assert_eq!(
        verbs(&runner),
        vec!["launchctl kickstart gui/501/dev.mahcode.daemon"]
    );

    let runner = simulated(Arc::new(AtomicBool::new(true)), true);
    let mgr = Launchd::new(&runner, 501, "/p.plist".into());
    mgr.start(true).unwrap();
    let v = verbs(&runner);
    assert_eq!(v[0], "launchctl bootout gui/501/dev.mahcode.daemon");
    assert_eq!(v.last().unwrap(), "launchctl bootstrap gui/501 /p.plist");
}

#[test]
fn restart_uses_kickstart_kill_and_stop_is_idempotent() {
    let loaded = Arc::new(AtomicBool::new(true));
    let runner = simulated(loaded.clone(), true);
    let mgr = Launchd::new(&runner, 501, "/p.plist".into());
    mgr.restart(false).unwrap();
    assert_eq!(
        verbs(&runner),
        vec!["launchctl kickstart -k gui/501/dev.mahcode.daemon"]
    );
    mgr.stop().unwrap();
    mgr.stop().unwrap();
    let bootouts = verbs(&runner)
        .iter()
        .filter(|c| c.contains("bootout"))
        .count();
    assert_eq!(bootouts, 1, "second stop sees the job unloaded");
}

#[test]
fn bootstrap_failure_tolerated_when_job_turns_out_loaded() {
    let loaded = Arc::new(AtomicBool::new(false));
    let flag = loaded.clone();
    let runner = FakeRunner::new(move |_, args| match args[0] {
        "bootstrap" => {
            flag.store(true, Ordering::SeqCst); // "already loaded" race
            fail(5)
        }
        "print" if flag.load(Ordering::SeqCst) => ok(PRINT_RUNNING),
        "print" => fail(113),
        _ => ok(""),
    });
    let mgr = Launchd::new(&runner, 501, "/p.plist".into()).with_retry_delay(Duration::ZERO);
    mgr.start(false).unwrap();
    assert!(loaded.load(Ordering::SeqCst));
}

#[test]
fn bootstrap_gives_up_after_retries() {
    let runner = FakeRunner::new(|_, args| {
        if args[0] == "bootstrap" || args[0] == "print" {
            fail(5)
        } else {
            ok("")
        }
    });
    let mgr = Launchd::new(&runner, 501, "/p.plist".into()).with_retry_delay(Duration::ZERO);
    assert!(mgr.start(false).is_err());
    let attempts = runner
        .calls()
        .iter()
        .filter(|c| c.contains("bootstrap"))
        .count();
    assert_eq!(attempts, 6);
}

#[test]
fn log_command_tails_the_log_file() {
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = Launchd::new(&runner, 501, "/p.plist".into());
    let (program, args) = mgr.log_command(Path::new("/l/daemon.log"), 50, true);
    assert_eq!(program, "tail");
    assert_eq!(args, vec!["-n", "50", "-F", "/l/daemon.log"]);
}
