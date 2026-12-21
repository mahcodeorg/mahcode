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
fn test_session_deletion_cleans_legacy_overseer_sidecar() {
    let (_dir, manager, session) = transcript_dir();
    let transcript_path = manager.session_path(&session);
    let parent = transcript_path.parent().expect("transcript parent");
    std::fs::create_dir_all(parent).expect("create transcript directory");
    let legacy_path = parent.join(format!("{session}.overseer.jsonl"));
    std::fs::write(&legacy_path, "legacy history remains inert\n").expect("create legacy sidecar");

    manager.delete_sessions(&[session]).expect("delete session files");
    assert!(!legacy_path.exists());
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
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 120,
            output_tokens: 45,
            reasoning_tokens: 80,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            ..Default::default()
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
