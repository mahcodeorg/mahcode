//! Tests for the background-process wake-up subscriber.

use std::sync::Arc;
use std::time::Duration;

use mahcode_core::{
    BackgroundProcess, EventBus, ProcessEngine, ProcessHost, ProcessStatus, SessionId,
};
use tokio::sync::mpsc;

use super::*;
use crate::process_registry::{ProcessRegistry, ProcessRegistryConfig};

fn registry(bus: &EventBus) -> ProcessRegistry {
    let dir = std::env::temp_dir()
        .join("mahcode-test-process-wake")
        .join(uuid::Uuid::new_v4().simple().to_string());
    ProcessRegistry::with_config(None, bus.clone(), dir, ProcessRegistryConfig::default())
}

/// Start a wake loop on `bus`; deliveries arrive on the returned receiver.
fn start(
    bus: &EventBus,
    registry: &ProcessRegistry,
) -> mpsc::UnboundedReceiver<(SessionId, String)> {
    let (tx, rx) = mpsc::unbounded_channel();
    let deliver: Deliver = Arc::new(move |session_id, text| {
        let tx = tx.clone();
        Box::pin(async move {
            let _ = tx.send((session_id, text));
        })
    });
    let registry = registry.clone();
    tokio::spawn(run_wake_loop(
        bus.subscribe(),
        move |process| registry.take_reported(&process.id),
        deliver,
    ));
    rx
}

async fn next(
    rx: &mut mpsc::UnboundedReceiver<(SessionId, String)>,
) -> Option<(SessionId, String)> {
    tokio::time::timeout(Duration::from_millis(300), rx.recv())
        .await
        .ok()
        .flatten()
}

#[tokio::test]
async fn finished_native_process_wakes_exactly_once() {
    let bus = EventBus::default();
    let registry = registry(&bus);
    let mut rx = start(&bus, &registry);
    let session = SessionId::new();
    let process = registry
        .register(BackgroundProcess::native(session, "cargo build"))
        .unwrap();
    for i in 0..50 {
        registry.append_output(&process.id, format!("line {i}\n").as_bytes());
    }
    registry.finish(&process.id, ProcessStatus::Exited, Some(1));
    registry.finish(&process.id, ProcessStatus::Exited, Some(1));
    // A duplicate event (e.g. replay) must not deliver again either.
    let finished = registry.get(&process.id).unwrap();
    let _ = bus.publish(SystemEvent::ProcessFinished {
        session_id: session,
        process: finished,
    });

    let (to, text) = next(&mut rx).await.expect("wake-up delivered");
    assert_eq!(to, session);
    assert!(
        text.starts_with(&format!(
            "[background process {} finished: exited exit 1 after 0s]\n$ cargo build\n",
            process.id
        )),
        "{text}"
    );
    assert!(text.ends_with("line 49"));
    assert!(text.contains("line 10\n"));
    assert!(!text.contains("line 9\n"), "only the last 40 lines");
    assert!(next(&mut rx).await.is_none(), "delivered twice");
}

#[tokio::test]
async fn killed_engine_and_reported_processes_do_not_wake() {
    let bus = EventBus::default();
    let registry = registry(&bus);
    let mut rx = start(&bus, &registry);
    let session = SessionId::new();

    let killed = registry
        .register(BackgroundProcess::native(session, "a"))
        .unwrap();
    registry.finish(&killed.id, ProcessStatus::Killed, None);

    let engine = registry
        .register(BackgroundProcess::new(
            "task-1",
            session,
            ProcessEngine::ClaudeCode,
            "b",
        ))
        .unwrap();
    registry.finish(&engine.id, ProcessStatus::Exited, Some(0));

    let reported = registry
        .register(BackgroundProcess::native(session, "c"))
        .unwrap();
    registry.mark_reported(&reported.id);
    registry.finish(&reported.id, ProcessStatus::Exited, Some(0));

    assert!(next(&mut rx).await.is_none());

    // The loop is still alive and wakes for a normal exit afterwards.
    let normal = registry
        .register(BackgroundProcess::native(session, "d"))
        .unwrap();
    registry.finish(&normal.id, ProcessStatus::Exited, None);
    let (_, text) = next(&mut rx).await.expect("normal exit wakes");
    assert!(text.starts_with(&format!(
        "[background process {} finished: exited exit unknown",
        normal.id
    )));
    assert!(text.ends_with("(no output)"));
}

#[test]
fn wake_message_formats_duration_and_tail() {
    let mut process = BackgroundProcess::native(SessionId::new(), "npm test");
    process.status = ProcessStatus::Exited;
    process.exit_code = Some(0);
    process.ended_at = Some(process.started_at + chrono::Duration::seconds(185));
    let text = wake_message(&process, "ok\n");
    assert_eq!(
        text,
        format!(
            "[background process {} finished: exited exit 0 after 3m 05s]\n$ npm test\nok",
            process.id
        )
    );
    assert_eq!(format_duration(chrono::Duration::seconds(7300)), "2h 01m");
    assert_eq!(format_duration(chrono::Duration::seconds(-3)), "0s");
}
