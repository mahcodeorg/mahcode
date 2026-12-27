//! Tests for [`ProcessRegistry`] and the `background_processes` table.

use std::sync::Arc;
use std::time::Duration;

use chrono::{TimeZone, Utc};
use mahcode_core::{
    BackgroundProcess, EventBus, ProcessEngine, ProcessHost, ProcessStatus, SessionId, SystemEvent,
};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

use super::{ProcessRegistry, ProcessRegistryConfig, read_tail};
use crate::Database;

fn config(output_ms: u64, poll_ms: u64) -> ProcessRegistryConfig {
    ProcessRegistryConfig {
        output_interval: Duration::from_millis(output_ms),
        poll_interval: Duration::from_millis(poll_ms),
        kill_grace: Duration::from_millis(500),
    }
}

fn registry(dir: &TempDir, cfg: ProcessRegistryConfig) -> (ProcessRegistry, Receiver<SystemEvent>) {
    let bus = EventBus::default();
    let rx = bus.subscribe();
    let registry = ProcessRegistry::with_config(None, bus, dir.path().join("processes"), cfg);
    (registry, rx)
}

async fn next_event(rx: &mut Receiver<SystemEvent>) -> SystemEvent {
    tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .expect("event within timeout")
        .expect("event received")
}

fn assert_quiet(rx: &mut Receiver<SystemEvent>) {
    assert!(rx.try_recv().is_err(), "expected no further events");
}

#[tokio::test]
async fn register_list_tail_and_finish() {
    let dir = TempDir::new().unwrap();
    let (registry, mut rx) = registry(&dir, config(0, 50));
    let session = SessionId::new();

    let mut first = BackgroundProcess::native(session, "echo one");
    first.started_at = Utc.timestamp_opt(1_000, 0).unwrap();
    let first = registry.register(first).unwrap();
    assert_eq!(first.log_path, registry.log_path_for(&first.id));
    assert!(first.log_path.starts_with(registry.log_dir()));
    assert!(
        first.log_path.exists(),
        "native log file is created on register"
    );
    match next_event(&mut rx).await {
        SystemEvent::ProcessStarted {
            session_id,
            process,
        } => {
            assert_eq!(session_id, session);
            assert_eq!(process, first);
        }
        other => panic!("unexpected {other:?}"),
    }

    let second = registry
        .register(BackgroundProcess::native(session, "echo two"))
        .unwrap();
    registry
        .register(BackgroundProcess::native(SessionId::new(), "other"))
        .unwrap();
    let ids: Vec<_> = registry.list(session).into_iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        vec![second.id.clone(), first.id.clone()],
        "newest first, session scoped"
    );

    registry.append_output(&first.id, b"hello ");
    registry.append_output(&first.id, b"world");
    assert_eq!(
        registry.tail(&first.id, 1024).as_deref(),
        Some("hello world")
    );
    assert_eq!(registry.tail(&first.id, 5).as_deref(), Some("world"));
    assert_eq!(
        registry.read_log_tail(&first.id, 5),
        Some(("world".into(), true))
    );
    assert_eq!(registry.tail("bp_missing", 10), None);

    let finished = registry
        .finish(&first.id, ProcessStatus::Exited, Some(3))
        .unwrap();
    assert_eq!(finished.status, ProcessStatus::Exited);
    assert_eq!(finished.exit_code, Some(3));
    assert!(finished.ended_at.is_some());
    // A second finish keeps the first terminal status.
    let again = registry
        .finish(&first.id, ProcessStatus::Killed, Some(9))
        .unwrap();
    assert_eq!(again.status, ProcessStatus::Exited);
    assert_eq!(again.exit_code, Some(3));
    assert!(
        registry
            .finish("bp_missing", ProcessStatus::Exited, None)
            .is_none()
    );
}

#[tokio::test]
async fn output_events_are_throttled_with_trailing_flush() {
    let dir = TempDir::new().unwrap();
    let (registry, mut rx) = registry(&dir, config(300, 50));
    let process = registry
        .register(BackgroundProcess::native(SessionId::new(), "build"))
        .unwrap();
    let _ = next_event(&mut rx).await; // ProcessStarted

    registry.append_output(&process.id, b"a");
    match next_event(&mut rx).await {
        SystemEvent::ProcessOutput {
            process_id, tail, ..
        } => {
            assert_eq!(process_id, process.id);
            assert_eq!(tail, "a");
        }
        other => panic!("unexpected {other:?}"),
    }
    for chunk in [b"b", b"c", b"d"] {
        registry.append_output(&process.id, chunk);
    }
    assert_quiet(&mut rx);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_quiet(&mut rx);
    match next_event(&mut rx).await {
        SystemEvent::ProcessOutput { tail, .. } => assert_eq!(tail, "abcd"),
        other => panic!("unexpected {other:?}"),
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_quiet(&mut rx);

    registry.append_output(&process.id, b"e");
    let _ = next_event(&mut rx).await; // immediate: interval elapsed
    registry.append_output(&process.id, b"f");
    registry.finish(&process.id, ProcessStatus::Exited, Some(0));
    match next_event(&mut rx).await {
        SystemEvent::ProcessOutput { tail, .. } => assert_eq!(tail, "abcdef", "final flush"),
        other => panic!("unexpected {other:?}"),
    }
    assert!(matches!(
        next_event(&mut rx).await,
        SystemEvent::ProcessFinished { .. }
    ));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_quiet(&mut rx);
}

#[test]
fn output_tail_is_capped_at_4kb() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("big.log");
    let mut text = "é".repeat(3000); // 6000 bytes, 2-byte chars
    text.push_str("END");
    std::fs::write(&path, &text).unwrap();
    let (tail, truncated) = read_tail(&path, super::OUTPUT_TAIL_BYTES);
    assert!(truncated);
    assert!(tail.len() <= super::OUTPUT_TAIL_BYTES);
    assert!(tail.ends_with("END"));
    assert!(!tail.contains('\u{FFFD}'), "never starts mid-character");
    assert_eq!(
        read_tail(&dir.path().join("missing"), 10),
        (String::new(), false)
    );
}

#[tokio::test]
async fn watch_log_follows_engine_log_until_finished() {
    let dir = TempDir::new().unwrap();
    let (registry, mut rx) = registry(&dir, config(0, 30));
    let log = dir.path().join("task-1.log");
    let mut process = BackgroundProcess::new(
        "task-1",
        SessionId::new(),
        ProcessEngine::Antigravity,
        "npm test",
    );
    process.log_path = log.clone();
    registry.register(process).unwrap();
    assert!(!log.exists(), "engine logs are not created by the registry");
    let _ = next_event(&mut rx).await;

    registry.watch_log("task-1");
    registry.watch_log("task-1"); // idempotent
    std::fs::write(&log, "line 1\n").unwrap();
    match next_event(&mut rx).await {
        SystemEvent::ProcessOutput {
            process_id, tail, ..
        } => {
            assert_eq!(process_id, "task-1");
            assert_eq!(tail, "line 1\n");
        }
        other => panic!("unexpected {other:?}"),
    }
    std::fs::write(&log, "line 1\nline 2\n").unwrap();
    match next_event(&mut rx).await {
        SystemEvent::ProcessOutput { tail, .. } => assert_eq!(tail, "line 1\nline 2\n"),
        other => panic!("unexpected {other:?}"),
    }
    registry.finish("task-1", ProcessStatus::Exited, Some(0));
    let _ = next_event(&mut rx).await; // final ProcessOutput
    assert!(matches!(
        next_event(&mut rx).await,
        SystemEvent::ProcessFinished { .. }
    ));
    std::fs::write(&log, "line 1\nline 2\nline 3\n").unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_quiet(&mut rx);
}

#[tokio::test]
async fn kill_rejects_engine_unknown_and_finished_processes() {
    let dir = TempDir::new().unwrap();
    let (registry, _rx) = registry(&dir, config(0, 50));
    let session = SessionId::new();
    registry
        .register(BackgroundProcess::new(
            "t",
            session,
            ProcessEngine::ClaudeCode,
            "x",
        ))
        .unwrap();
    assert!(registry.kill("t").unwrap_err().contains("not killable"));
    assert!(registry.kill("nope").unwrap_err().contains("unknown"));
    let native = registry
        .register(BackgroundProcess::native(session, "y"))
        .unwrap();
    registry.finish(&native.id, ProcessStatus::Exited, Some(0));
    assert!(
        registry
            .kill(&native.id)
            .unwrap_err()
            .contains("not running")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn kill_terminates_the_whole_process_group() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;

    let dir = TempDir::new().unwrap();
    let (registry, mut rx) = registry(&dir, config(0, 50));
    let mut child = std::process::Command::new("sh")
        .args(["-c", "sleep 30 & echo $!; wait"])
        .stdout(std::process::Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let grandchild: u32 = line.trim().parse().unwrap();

    let mut process = BackgroundProcess::native(SessionId::new(), "sleep 30");
    process.pid = Some(child.id());
    let process = registry.register(process).unwrap();
    let _ = next_event(&mut rx).await;

    let killed = registry.kill(&process.id).unwrap();
    assert_eq!(killed.status, ProcessStatus::Killed);
    assert!(killed.ended_at.is_some());
    match next_event(&mut rx).await {
        SystemEvent::ProcessFinished { process, .. } => {
            assert_eq!(process.status, ProcessStatus::Killed)
        }
        other => panic!("unexpected {other:?}"),
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().unwrap().is_some() && !super::process_signals::pid_alive(grandchild) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "process group still alive"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        registry
            .kill(&process.id)
            .unwrap_err()
            .contains("not running")
    );
}

fn dead_pid() -> u32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

#[tokio::test]
async fn startup_recovery_marks_dead_and_engine_processes_lost() {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let session = SessionId::new();
    let mut dead = BackgroundProcess::native(session, "dead");
    dead.pid = Some(dead_pid());
    let mut alive = BackgroundProcess::native(session, "alive");
    alive.pid = Some(std::process::id());
    let engine = BackgroundProcess::new("task-9", session, ProcessEngine::Antigravity, "ag");
    let mut done = BackgroundProcess::native(session, "done");
    done.status = ProcessStatus::Exited;
    done.exit_code = Some(0);
    for process in [&dead, &alive, &engine, &done] {
        db.upsert_background_process(process).unwrap();
    }

    let registry = ProcessRegistry::with_config(
        Some(Arc::clone(&db)),
        EventBus::default(),
        dir.path().to_path_buf(),
        config(0, 50),
    );
    let status = |id: &str| db.get_background_process(id).unwrap().unwrap().status;
    assert_eq!(status(&dead.id), ProcessStatus::Lost);
    assert_eq!(status("task-9"), ProcessStatus::Lost);
    // On Windows nothing outlives the daemon that started it, so a pid found
    // at startup is never taken up again, whatever runs under it now.
    let kept = if cfg!(unix) { ProcessStatus::Running } else { ProcessStatus::Lost };
    assert_eq!(status(&alive.id), kept);
    assert_eq!(status(&done.id), ProcessStatus::Exited);
    assert!(
        db.get_background_process(&dead.id)
            .unwrap()
            .unwrap()
            .ended_at
            .is_some()
    );
    assert_eq!(registry.get(&alive.id).unwrap().status, kept);
    assert!(registry.recover().is_empty(), "recovery is idempotent");
}

#[test]
fn database_round_trip_and_ordering() {
    let db = Database::open_in_memory().unwrap();
    let session = SessionId::new();
    let mut older = BackgroundProcess::new("task-1", session, ProcessEngine::ClaudeCode, "cargo t");
    older.started_at = Utc.timestamp_opt(100, 123_000).unwrap();
    older.cwd = Some("/repo".into());
    older.pid = Some(4242);
    older.log_path = "/tmp/task-1.log".into();
    older.tool_call_id = Some("call_1".into());
    older.detached = true;
    let mut newer = BackgroundProcess::native(session, "npm run dev");
    newer.started_at = Utc.timestamp_opt(200, 0).unwrap();
    newer.status = ProcessStatus::Killed;
    newer.exit_code = Some(-15);
    newer.ended_at = Some(Utc.timestamp_opt(300, 0).unwrap());
    db.upsert_background_process(&older).unwrap();
    db.upsert_background_process(&newer).unwrap();

    assert_eq!(
        db.get_background_process("task-1").unwrap(),
        Some(older.clone())
    );
    assert_eq!(
        db.list_background_processes(session).unwrap(),
        vec![newer.clone(), older.clone()]
    );
    assert_eq!(
        db.list_running_background_processes().unwrap(),
        vec![older.clone()]
    );
    assert!(
        db.list_background_processes(SessionId::new())
            .unwrap()
            .is_empty()
    );

    older.status = ProcessStatus::Exited;
    db.upsert_background_process(&older).unwrap();
    assert!(db.list_running_background_processes().unwrap().is_empty());
    assert_eq!(db.delete_session_processes(session).unwrap(), 2);
    assert_eq!(db.get_background_process("task-1").unwrap(), None);
}
