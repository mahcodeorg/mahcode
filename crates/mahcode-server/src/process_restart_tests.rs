//! A `background: true` shell process survives a daemon restart: a new
//! registry over the same database and log dir re-attaches to it, streams
//! its log and finishes it once it exits.

use std::sync::Arc;
use std::time::Duration;

use mahcode_core::tool::AsyncTool;
use mahcode_core::{
    EventBus, MessageId, ProcessHost, ProcessStatus, SessionId, SystemEvent, ToolContext,
};
use mahcode_tools::ShellTool;
use serde_json::json;
use tempfile::TempDir;

use super::{ProcessRegistry, ProcessRegistryConfig};
use crate::Database;

const TICKER: &str = "i=0; while [ $i -lt 25 ]; do echo tick $i; i=$((i+1)); sleep 0.1; done";

fn config() -> ProcessRegistryConfig {
    ProcessRegistryConfig {
        output_interval: Duration::ZERO,
        poll_interval: Duration::from_millis(50),
        kill_grace: Duration::from_millis(500),
    }
}

fn pid_alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// After a real restart the orphan is reaped by init; in-process the test
/// itself is still the parent, so reap the zombie the same way.
fn reap_in_background(pid: u32) {
    std::thread::spawn(move || {
        for _ in 0..500 {
            // SAFETY: non-blocking wait on our own child pid.
            let reaped = unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) };
            if reaped != 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
}

#[test]
fn background_process_survives_registry_restart() {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let log_dir = dir.path().join("processes");
    let session = SessionId::new();

    // "Daemon" #1: start the process, then drop every task it owns.
    let first = tokio::runtime::Runtime::new().unwrap();
    let (process, output) = first.block_on(async {
        let registry = ProcessRegistry::with_config(
            Some(Arc::clone(&db)),
            EventBus::default(),
            log_dir.clone(),
            config(),
        );
        let ctx = ToolContext::new(session, MessageId::new(), dir.path().to_path_buf())
            .with_process_host(Arc::new(registry.clone()) as Arc<dyn ProcessHost>);
        let result = ShellTool
            .execute(
                &ctx,
                "call-bg",
                json!({ "command": TICKER, "background": true }),
            )
            .await
            .expect("background start");
        (registry.list(session).remove(0), result.output)
    });
    first.shutdown_background();
    assert!(output.contains("It is still running."), "{output}");
    assert!(output.contains("tick 0"));

    let pid = process.pid.expect("pid recorded");
    assert!(pid_alive(pid), "process must survive the daemon going away");
    reap_in_background(pid);
    let size_at_restart = std::fs::metadata(&process.log_path).unwrap().len();

    // "Daemon" #2: recovery re-attaches, streams and finishes it.
    let second = tokio::runtime::Runtime::new().unwrap();
    second.block_on(async {
        let bus = EventBus::default();
        let mut events = bus.subscribe();
        let registry = ProcessRegistry::with_config(Some(Arc::clone(&db)), bus, log_dir, config());
        assert_eq!(
            registry.get(&process.id).unwrap().status,
            ProcessStatus::Running
        );

        let mut streamed = false;
        let finished = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                match events.recv().await.expect("event") {
                    SystemEvent::ProcessOutput {
                        process_id, tail, ..
                    } if process_id == process.id => {
                        streamed |= tail.len() as u64 > size_at_restart;
                    }
                    SystemEvent::ProcessFinished { process: done, .. } if done.id == process.id => {
                        return done;
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("recovered process finishes");

        assert!(
            streamed,
            "new registry streamed output written after the restart"
        );
        assert_eq!(finished.status, ProcessStatus::Exited);
        let log = std::fs::read_to_string(&process.log_path).unwrap();
        assert!(log.len() as u64 > size_at_restart, "log kept growing");
        assert!(log.ends_with("tick 24\n"), "{log}");
        assert!(!pid_alive(pid));
    });
}
