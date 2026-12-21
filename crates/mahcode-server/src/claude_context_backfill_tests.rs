//! Tests for the Claude Code context-size backfill.

use chrono::Utc;
use mahcode_core::{Message, MessageId, Role, Session, SessionId, TokenUsage};

use super::run_backfill;
use crate::db::{Database, ProjectRecord};

fn test_db() -> Database {
    let db = Database::open_in_memory().expect("db");
    db.insert_project(&ProjectRecord {
        id: "stats".into(),
        path: "/tmp/stats".into(),
        name: "stats".into(),
        created_at: Utc::now(),
    })
    .expect("project");
    db
}

fn seed(db: &Database, conversation: &str, usage: TokenUsage) -> (SessionId, MessageId) {
    let sid = db.insert_session(&Session::new("coder", "stats", None)).expect("session");
    db.bind_engine_conversation(&sid, "claude_code", conversation).expect("bind");
    db.set_last_engine(&sid, "claude_code").expect("engine");
    let id = MessageId::new();
    db.insert_message(&Message {
        id,
        session_id: sid,
        role: Role::Assistant,
        content: "x".into(),
        thinking: None,
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        token_usage: Some(usage),
        created_at: Utc::now(),
    })
    .expect("message");
    (sid, id)
}

fn context_of(db: &Database, sid: SessionId) -> Option<u64> {
    db.session_message_stats().expect("stats").get(&sid).and_then(|s| s.context_tokens)
}

fn entry(sidechain: bool, input: u64, read: u64, write: u64) -> String {
    format!(
        r#"{{"type":"assistant","isSidechain":{sidechain},"message":{{"usage":{{"input_tokens":{input},"cache_read_input_tokens":{read},"cache_creation_input_tokens":{write}}}}}}}"#
    )
}

fn write_transcript(root: &std::path::Path, conversation: &str, lines: &[String]) {
    let dir = root.join("-home-me-proj");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join(format!("{conversation}.jsonl")), lines.join("\n") + "\n").expect("write");
}

fn old_usage() -> TokenUsage {
    TokenUsage { input_tokens: 5, output_tokens: 9, ..TokenUsage::default() }
}

#[test]
fn main_thread_entry_wins_over_later_sidechain() {
    let tmp = tempfile::tempdir().expect("tmp");
    let db = test_db();
    let (sid, _) = seed(&db, "conv-1", old_usage());
    write_transcript(
        tmp.path(),
        "conv-1",
        &[
            entry(false, 1, 100, 10),
            entry(false, 2, 300, 40),
            "not json".into(),
            entry(true, 9, 9_000, 900),
        ],
    );
    let report = run_backfill(&db, tmp.path(), 10);
    assert_eq!((report.candidates, report.updated, report.skipped), (1, 1, 0));
    assert_eq!(context_of(&db, sid), Some(342));
}

#[test]
fn missing_transcript_is_skipped() {
    let tmp = tempfile::tempdir().expect("tmp");
    let db = test_db();
    let (sid, _) = seed(&db, "absent", old_usage());
    let report = run_backfill(&db, tmp.path(), 10);
    assert_eq!((report.candidates, report.updated, report.skipped), (1, 0, 1));
    assert_eq!(context_of(&db, sid), None);
}

#[test]
fn message_with_context_tokens_is_untouched() {
    let tmp = tempfile::tempdir().expect("tmp");
    let db = test_db();
    let usage = TokenUsage { context_tokens: Some(777), ..old_usage() };
    let (sid, _) = seed(&db, "conv-2", usage);
    write_transcript(tmp.path(), "conv-2", &[entry(false, 1, 2, 3)]);
    let report = run_backfill(&db, tmp.path(), 10);
    assert_eq!(report.candidates, 0);
    assert_eq!(context_of(&db, sid), Some(777));
}
