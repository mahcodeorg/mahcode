//! Windows: web terminals and background shell commands with real processes.
//!
//! An integration test, so it runs while parts of the library's own tests
//! still need Unix.
#![cfg(windows)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use mahcode_core::tool::AsyncTool;
use mahcode_core::{
    BackgroundProcess, EventBus, MessageId, ProcessHost, ProcessStatus, SessionId, ToolContext,
};
use mahcode_server::db::Database;
use mahcode_server::process_registry::{ProcessRegistry, ProcessRegistryConfig};
use mahcode_server::terminals::{TerminalRegistry, TerminalStatus};
use mahcode_tools::ShellTool;

const PATIENCE: Duration = Duration::from_secs(60);

/// Whether Windows lists a process with `pid`.
fn running(pid: u32) -> bool {
    let listed = std::process::Command::new("tasklist")
        .args(["/NH", "/FO", "CSV", "/FI", &format!("PID eq {pid}")])
        .output()
        .expect("tasklist runs");
    String::from_utf8_lossy(&listed.stdout).contains(&format!("\"{pid}\""))
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

struct Terminal {
    registry: TerminalRegistry,
    id: String,
    output: tokio::sync::broadcast::Receiver<Vec<u8>>,
    seen: String,
}

impl Terminal {
    fn open(dir: &Path) -> Self {
        let registry = TerminalRegistry::new(None);
        let record = registry
            .create("project", dir.to_str().unwrap(), None, 120, 30, false)
            .expect("create terminal");
        let (_snapshot, output, status) = registry.subscribe(&record.id).expect("subscribe");
        assert_eq!(status, TerminalStatus::Running);
        Self {
            registry,
            id: record.id,
            output,
            seen: String::new(),
        }
    }

    fn type_line(&self, line: &str) {
        self.registry
            .write(&self.id, format!("{line}\r").as_bytes())
            .expect("write");
    }

    /// Reads until `tag<digits>;` appears. The typed line never matches: it
    /// builds the tag from two halves.
    async fn number(&mut self, tag: &str) -> u32 {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let found = self.seen.split(tag).skip(1).find_map(|rest| {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                rest[digits.len()..]
                    .starts_with(';')
                    .then(|| digits.parse().ok())?
            });
            if let Some(number) = found {
                return number;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "no {tag} in {}",
                self.seen
            );
            if let Ok(Ok(chunk)) =
                tokio::time::timeout(Duration::from_millis(200), self.output.recv()).await
            {
                self.seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        }
    }
}

#[tokio::test]
async fn closing_a_terminal_ends_everything_started_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut terminal = Terminal::open(dir.path());
    terminal.type_line("Write-Output ('SHE' + 'LL=' + $PID + ';')");
    let shell = terminal.number("SHELL=").await;
    // A process on its own console: only the job can reach it.
    terminal.type_line(
        "$p = Start-Process ping.exe -ArgumentList '-n','90','127.0.0.1' -WindowStyle Hidden -PassThru; Write-Output ('CHI' + 'LD=' + $p.Id + ';')",
    );
    let child = terminal.number("CHILD=").await;
    assert!(running(shell) && running(child));

    assert!(terminal.registry.kill(&terminal.id));
    until("terminal processes end", || {
        !running(shell) && !running(child)
    })
    .await;
}

#[tokio::test]
async fn a_terminal_takes_input_resizes_and_reports_its_exit() {
    let dir = tempfile::tempdir().unwrap();
    let mut terminal = Terminal::open(dir.path());
    assert!(terminal.registry.resize(&terminal.id, 101, 33).unwrap());
    terminal.type_line("Write-Output ('WID' + 'TH=' + $Host.UI.RawUI.WindowSize.Width + ';')");
    assert_eq!(terminal.number("WIDTH=").await, 101);

    terminal.type_line("exit 3");
    let (registry, id) = (terminal.registry.clone(), terminal.id.clone());
    until("the exit is seen", || {
        registry.get(&id).unwrap().status == TerminalStatus::Exited { code: Some(3) }
    })
    .await;
    until("input is refused", || registry.write(&id, b"x").is_err()).await;
}

fn registry(db: Option<Arc<Database>>, dir: &Path) -> ProcessRegistry {
    let config = ProcessRegistryConfig {
        poll_interval: Duration::from_millis(100),
        ..ProcessRegistryConfig::default()
    };
    ProcessRegistry::with_config(db, EventBus::default(), dir.to_path_buf(), config)
}

#[tokio::test]
async fn a_background_command_is_listed_read_and_stopped_with_its_children() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(None, dir.path());
    let session = SessionId::new();
    let ctx = ToolContext::new(session, MessageId::new(), dir.path().to_path_buf())
        .with_process_host(Arc::new(registry.clone()));
    let command = if ShellTool.description().contains("Git Bash") {
        "sleep 90 & echo CHILD=\"$(cat /proc/$!/winpid);\"; wait"
    } else {
        "$p = Start-Process ping.exe -ArgumentList '-n','90','127.0.0.1' -WindowStyle Hidden -PassThru; Write-Output ('CHILD=' + $p.Id + ';'); Start-Sleep 90"
    };
    let started = ShellTool
        .execute(
            &ctx,
            "call",
            json!({ "command": command, "background": true }),
        )
        .await
        .expect("background start");
    assert!(!started.is_error, "{}", started.output);

    let listed = registry.list(session);
    assert_eq!(listed.len(), 1);
    let process = &listed[0];
    let child_of = |log: String| -> Option<u32> {
        let rest = log.split("CHILD=").nth(1)?;
        rest.split(';').next()?.parse().ok()
    };
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while registry
        .tail(&process.id, 4096)
        .and_then(child_of)
        .is_none()
    {
        assert!(
            tokio::time::Instant::now() < deadline,
            "no child pid; status {:?}, log {:?}",
            registry.get(&process.id).map(|p| p.status),
            registry.tail(&process.id, 4096)
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let child = registry.tail(&process.id, 4096).and_then(child_of).unwrap();
    assert!(running(child));

    let killed = registry.kill(&process.id).expect("kill");
    assert_eq!(killed.status, ProcessStatus::Killed);
    until("the tree ends", || !running(child)).await;
    assert!(
        registry
            .kill(&process.id)
            .unwrap_err()
            .contains("not running")
    );
}

#[tokio::test]
async fn a_recorded_pid_from_an_earlier_daemon_is_never_trusted() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let earlier = registry(Some(Arc::clone(&db)), dir.path());
    // This test's own pid stands for one Windows has given to someone else.
    let mut process = BackgroundProcess::native(SessionId::new(), "old");
    process.pid = Some(std::process::id());
    let process = earlier.register(process).unwrap();
    drop(earlier);

    let restarted = registry(Some(db), dir.path());
    assert_eq!(
        restarted.get(&process.id).unwrap().status,
        ProcessStatus::Lost
    );
    assert!(restarted.kill(&process.id).is_err());
}
