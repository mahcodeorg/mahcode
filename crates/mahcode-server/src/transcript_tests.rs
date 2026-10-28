//! Unit tests for the JSONL transcript engine.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `transcript.rs`.

use std::fs::OpenOptions;
use std::io::Write;

use chrono::Utc;
use serde_json::json;
use tempfile::tempdir;

use super::*;
use mahcode_core::{Role, SessionId, TokenUsage, ToolCall};

fn entry(step_index: usize, role: Role, content: &str) -> TranscriptEntry {
    TranscriptEntry {
        step_index,
        timestamp: Utc::now(),
        role,
        content: content.to_string(),
        thinking: None,
        tool_calls: Vec::new(),
        token_usage: None,
        duration_ms: None,
    }
}

fn transcript_dir() -> (tempfile::TempDir, TranscriptManager, SessionId) {
    let dir = tempdir().expect("temp directory");
    let manager = TranscriptManager::new(dir.path().join("transcripts"));
    let session = SessionId::new();
    (dir, manager, session)
}

// ---------------------------------------------------------------------------
// Directory creation
// ---------------------------------------------------------------------------

#[test]
fn test_append_creates_base_directory() {
    let (_dir, manager, session) = transcript_dir();
    let base = manager.session_path(&session);
    let session_dir = base.parent().expect("session directory");
    assert!(!session_dir.exists());

    manager
        .append_step(&session, &entry(0, Role::User, "hello"))
        .expect("first append creates directory and file");

    assert!(session_dir.is_dir());
    assert!(base.is_file());
}

#[test]
fn test_overseer_append_creates_base_directory() {
    let (_dir, manager, session) = transcript_dir();
    let base = manager.overseer_path(&session);
    let session_dir = base.parent().expect("session directory");
    assert!(!session_dir.exists());

    let record = crate::OverseerRunRecord {
        id: "run-001".to_string(),
        session_id: session,
        recipe: "watcher".to_string(),
        trigger: "turn_complete".to_string(),
        messages_digested: 2,
        thinking: Some("all good".to_string()),
        action_taken: "none".to_string(),
        tool_calls: Vec::new(),
        duration_ms: 7,
        created_at: Utc::now(),
    };
    manager
        .append_overseer_run(&session, &record)
        .expect("first overseer append creates directory and file");

    assert!(base.parent().expect("overseer parent exists").is_dir());
    assert!(base.is_file());
}

// ---------------------------------------------------------------------------
// Steps: order, missing file, limit
// ---------------------------------------------------------------------------

#[test]
fn test_steps_preserve_append_order() {
    let (_dir, manager, session) = transcript_dir();
    for i in 0..5 {
        manager
            .append_step(&session, &entry(i, Role::Assistant, &format!("step {i}")))
            .expect("append step");
    }

    let steps = manager.read_steps(&session, None).expect("read steps");
    assert_eq!(steps.len(), 5);
    for (i, step) in steps.iter().enumerate() {
        assert_eq!(step.step_index, i);
        assert_eq!(step.role, Role::Assistant);
        assert_eq!(step.content, format!("step {i}"));
        assert!(step.thinking.is_none());
        assert!(step.tool_calls.is_empty());
        assert!(step.token_usage.is_none());
        assert!(step.duration_ms.is_none());
    }
}

#[test]
fn test_read_steps_missing_file_returns_empty() {
    let (_dir, manager, session) = transcript_dir();
    let steps = manager
        .read_steps(&session, None)
        .expect("read missing file");
    assert!(steps.is_empty());
}

#[test]
fn test_limit_returns_last_n_entries() {
    let (_dir, manager, session) = transcript_dir();
    for i in 0..10 {
        manager
            .append_step(&session, &entry(i, Role::Assistant, &format!("step {i}")))
            .expect("append step");
    }

    let steps = manager.read_steps(&session, Some(3)).expect("read limited");
    assert_eq!(steps.len(), 3);
    assert_eq!(
        steps
            .iter()
            .map(|step| step.step_index)
            .collect::<Vec<usize>>(),
        vec![7, 8, 9]
    );
}

#[test]
fn test_limit_exceeding_entry_count_returns_all() {
    let (_dir, manager, session) = transcript_dir();
    manager
        .append_step(&session, &entry(0, Role::User, "only one"))
        .expect("append step");

    let steps = manager
        .read_steps(&session, Some(100))
        .expect("read limited");
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].content, "only one");
}

#[test]
fn test_optional_fields_survive_jsonl_round_trip() {
    let (_dir, manager, session) = transcript_dir();
    let entry = TranscriptEntry {
        step_index: 0,
        timestamp: Utc::now(),
        role: Role::Assistant,
        content: "I will read the file first.".to_string(),
        thinking: Some("plan: inspect README.md, then summarize".to_string()),
        tool_calls: vec![ToolCall {
            id: "call-1".to_string(),
            name: "read".to_string(),
            arguments: json!({"path": "README.md"}),
        }],
        token_usage: Some(TokenUsage {
            input_tokens: 120,
            output_tokens: 45,
            reasoning_tokens: 80,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        }),
        duration_ms: Some(1_234),
    };
    manager
        .append_step(&session, &entry)
        .expect("append rich entry");

    let steps = manager.read_steps(&session, None).expect("read steps");
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0], entry);
}

// ---------------------------------------------------------------------------
// Overseer runs
// ---------------------------------------------------------------------------

#[test]
fn test_overseer_runs_append_and_read() {
    let (_dir, manager, session) = transcript_dir();
    assert!(
        manager
            .read_overseer_runs(&session, None)
            .expect("read missing overseer log")
            .is_empty()
    );

    let record = crate::OverseerRunRecord {
        id: "run-001".to_string(),
        session_id: session,
        recipe: "watcher".to_string(),
        trigger: "turn_complete".to_string(),
        messages_digested: 2,
        thinking: Some("all good".to_string()),
        action_taken: "none".to_string(),
        tool_calls: Vec::new(),
        duration_ms: 7,
        created_at: Utc::now(),
    };
    manager
        .append_overseer_run(&session, &record)
        .expect("append overseer run");

    let records = manager
        .read_overseer_runs(&session, None)
        .expect("read overseer");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id, "run-001");
    assert_eq!(records[0].session_id, session);
    assert_eq!(records[0].recipe, "watcher");
    assert_eq!(records[0].trigger, "turn_complete");
    assert_eq!(records[0].messages_digested, 2);
    assert_eq!(records[0].thinking.as_deref(), Some("all good"));
    assert_eq!(records[0].action_taken, "none");
    assert!(records[0].tool_calls.is_empty());
    assert_eq!(records[0].duration_ms, 7);

    // Step and overseer logs are separate files; steps stay empty.
    assert!(
        manager
            .read_steps(&session, None)
            .expect("read steps")
            .is_empty()
    );
}

#[test]
fn test_overseer_limit_returns_last_n_records() {
    let (_dir, manager, session) = transcript_dir();
    let base = |i: usize| crate::OverseerRunRecord {
        id: format!("run-{i:03}"),
        session_id: session,
        recipe: "watcher".to_string(),
        trigger: "turn_complete".to_string(),
        messages_digested: i,
        thinking: None,
        action_taken: "none".to_string(),
        tool_calls: Vec::new(),
        duration_ms: i as u64,
        created_at: Utc::now(),
    };
    for i in 0..4 {
        manager
            .append_overseer_run(&session, &base(i))
            .expect("append overseer run");
    }

    let records = manager
        .read_overseer_runs(&session, Some(2))
        .expect("read limited");
    assert_eq!(records.len(), 2);
    assert_eq!(
        records.iter().map(|r| r.id.as_str()).collect::<Vec<&str>>(),
        vec!["run-002", "run-003"]
    );
}

// ---------------------------------------------------------------------------
// Corruption tolerance
// ---------------------------------------------------------------------------

#[test]
fn test_corrupted_jsonl_line_is_skipped() {
    let (_dir, manager, session) = transcript_dir();
    manager
        .append_step(&session, &entry(0, Role::User, "first"))
        .expect("append first step");

    // Corrupt the file directly with a malformed line followed by a newline.
    OpenOptions::new()
        .append(true)
        .open(manager.session_path(&session))
        .expect("open transcript for corruption")
        .write_all(b"{broken json\n")
        .expect("write corrupted line");

    manager
        .append_step(&session, &entry(2, Role::User, "third"))
        .expect("append step after corruption");

    let steps = manager
        .read_steps(&session, None)
        .expect("read skips corruption");
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].content, "first");
    assert_eq!(steps[1].content, "third");
    assert_eq!(steps[1].step_index, 2);
}

#[test]
fn test_corrupted_overseer_jsonl_line_is_skipped() {
    let (_dir, manager, session) = transcript_dir();
    let record = crate::OverseerRunRecord {
        id: "run-001".to_string(),
        session_id: session,
        recipe: "watcher".to_string(),
        trigger: "turn_complete".to_string(),
        messages_digested: 1,
        thinking: None,
        action_taken: "none".to_string(),
        tool_calls: Vec::new(),
        duration_ms: 1,
        created_at: Utc::now(),
    };
    manager
        .append_overseer_run(&session, &record)
        .expect("append first overseer run");

    OpenOptions::new()
        .append(true)
        .open(manager.overseer_path(&session))
        .expect("open overseer log for corruption")
        .write_all(b"{not json\n")
        .expect("write corrupted line");

    let records = manager
        .read_overseer_runs(&session, None)
        .expect("read skips corruption");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id, "run-001");
}

// ---------------------------------------------------------------------------
// Path helpers
// ---------------------------------------------------------------------------

#[test]
fn test_session_and_overseer_paths_are_distinct() {
    let (_dir, manager, session) = transcript_dir();
    assert_ne!(
        manager.session_path(&session),
        manager.overseer_path(&session)
    );
    assert_eq!(
        manager
            .session_path(&session)
            .extension()
            .and_then(|ext| ext.to_str()),
        Some("jsonl")
    );
    assert!(
        manager
            .overseer_path(&session)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with(".overseer.jsonl")
    );
    // Paths embed the session id so different sessions collide nowhere.
    let other = SessionId::new();
    assert_ne!(manager.session_path(&session), manager.session_path(&other));
    assert_ne!(
        manager.overseer_path(&session),
        manager.overseer_path(&other)
    );
}
