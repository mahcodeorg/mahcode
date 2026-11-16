//! Tests for background process records and their event wire format.

use super::*;
use crate::event::SystemEvent;
use serde_json::json;

#[test]
fn enums_serialize_snake_case_and_round_trip_through_as_str() {
    for (engine, wire) in [
        (ProcessEngine::Native, "native"),
        (ProcessEngine::Antigravity, "antigravity"),
        (ProcessEngine::ClaudeCode, "claude_code"),
    ] {
        assert_eq!(serde_json::to_value(engine).unwrap(), json!(wire));
        assert_eq!(engine.as_str(), wire);
        assert_eq!(ProcessEngine::parse(wire), Some(engine));
    }
    for (status, wire) in [
        (ProcessStatus::Running, "running"),
        (ProcessStatus::Exited, "exited"),
        (ProcessStatus::Killed, "killed"),
        (ProcessStatus::Lost, "lost"),
    ] {
        assert_eq!(serde_json::to_value(status).unwrap(), json!(wire));
        assert_eq!(ProcessStatus::parse(wire), Some(status));
        assert_eq!(status.is_terminal(), status != ProcessStatus::Running);
    }
    assert_eq!(ProcessEngine::parse("bogus"), None);
    assert_eq!(ProcessStatus::parse("bogus"), None);
}

#[test]
fn native_record_defaults() {
    let session_id = SessionId::new();
    let process = BackgroundProcess::native(session_id, "sleep 1");
    assert!(process.id.starts_with("bp_"));
    assert_eq!(process.engine, ProcessEngine::Native);
    assert!(process.is_running());
    assert!(process.killable);
    assert!(process.log_path.as_os_str().is_empty());

    let engine = BackgroundProcess::new("task-1", session_id, ProcessEngine::Antigravity, "x");
    assert!(!engine.killable);
}

#[test]
fn process_events_have_expected_json_shape() {
    let session_id = SessionId::new();
    let mut process = BackgroundProcess::native(session_id, "npm run dev");
    process.pid = Some(42);
    process.log_path = "/tmp/bp.log".into();

    let started = serde_json::to_value(SystemEvent::ProcessStarted {
        session_id,
        process: process.clone(),
    })
    .unwrap();
    assert_eq!(started["type"], json!("process_started"));
    assert_eq!(started["session_id"], json!(session_id.0.to_string()));
    assert_eq!(started["process"]["engine"], json!("native"));
    assert_eq!(started["process"]["status"], json!("running"));
    assert_eq!(started["process"]["pid"], json!(42));
    assert_eq!(started["process"]["log_path"], json!("/tmp/bp.log"));
    assert_eq!(started["process"]["killable"], json!(true));
    assert_eq!(started["process"]["exit_code"], json!(null));

    let output = serde_json::to_value(SystemEvent::ProcessOutput {
        session_id,
        process_id: process.id.clone(),
        tail: "ready on :3000\n".into(),
    })
    .unwrap();
    assert_eq!(
        output,
        json!({
            "type": "process_output",
            "session_id": session_id.0.to_string(),
            "process_id": process.id,
            "tail": "ready on :3000\n",
        })
    );

    process.status = ProcessStatus::Exited;
    process.exit_code = Some(0);
    let finished = serde_json::to_value(SystemEvent::ProcessFinished {
        session_id,
        process: process.clone(),
    })
    .unwrap();
    assert_eq!(finished["type"], json!("process_finished"));
    assert_eq!(finished["process"]["status"], json!("exited"));
    assert_eq!(finished["process"]["exit_code"], json!(0));
    let back: SystemEvent = serde_json::from_value(finished).unwrap();
    assert_eq!(
        back,
        SystemEvent::ProcessFinished {
            session_id,
            process
        }
    );
}
