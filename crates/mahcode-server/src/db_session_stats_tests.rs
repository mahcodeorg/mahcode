//! Tests for the batched session message statistics query.

use chrono::{Duration, Utc};
use mahcode_core::{Message, MessageId, Role, Session, SessionId, TokenUsage};

use crate::db::{Database, ProjectRecord};

fn seed_session(db: &Database) -> SessionId {
    db.insert_session(&Session::new("coder", "stats", None))
        .expect("insert session")
}

fn add(db: &Database, sid: SessionId, role: Role, input: Option<u64>, age_secs: i64) {
    let usage = input.map(|input_tokens| TokenUsage {
        input_tokens,
        ..TokenUsage::default()
    });
    db.insert_message(&Message {
        id: MessageId::new(),
        session_id: sid,
        role,
        content: "x".into(),
        thinking: None,
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        token_usage: usage,
        created_at: Utc::now() - Duration::seconds(age_secs),
    })
    .expect("insert message");
}

#[test]
fn stats_are_batched_per_session() {
    let db = Database::open_in_memory().expect("db");
    db.insert_project(&ProjectRecord {
        id: "stats".into(),
        path: "/tmp/stats".into(),
        name: "stats".into(),
        created_at: Utc::now(),
    })
    .expect("project");
    let a = seed_session(&db);
    let b = seed_session(&db);
    let empty = seed_session(&db);
    add(&db, a, Role::User, None, 30);
    add(&db, a, Role::Assistant, Some(1_000), 20);
    add(&db, a, Role::Assistant, Some(84_000), 10);
    add(&db, b, Role::User, None, 5);
    add(&db, b, Role::Assistant, Some(0), 4);

    let stats = db.session_message_stats().expect("stats");
    assert_eq!(stats[&a].message_count, 3);
    assert_eq!(stats[&a].context_tokens, Some(84_000));
    assert!(stats[&a].last_message_at.is_some());
    assert_eq!(stats[&b].message_count, 2);
    assert_eq!(stats[&b].context_tokens, None);
    assert!(stats[&b].last_message_at > stats[&a].last_message_at);
    assert!(!stats.contains_key(&empty));
}

#[test]
fn stats_query_uses_message_indexes() {
    let db = Database::open_in_memory().expect("db");
    let conn = db.lock();
    let mut stmt = conn
        .prepare(&format!(
            "EXPLAIN QUERY PLAN {}",
            crate::db::session_stats::SESSION_STATS_SQL
        ))
        .expect("prepare");
    let plan: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(3))
        .expect("plan")
        .map(|r| r.expect("row"))
        .collect();
    let joined = plan.join("\n");
    assert!(!joined.contains("SCAN m"), "full scan of messages:\n{joined}");
    assert!(joined.contains("idx_messages_session"), "{joined}");
}

fn add_usage(db: &Database, sid: SessionId, usage: TokenUsage) {
    db.insert_message(&Message {
        id: MessageId::new(),
        session_id: sid,
        role: Role::Assistant,
        content: "x".into(),
        thinking: None,
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        token_usage: Some(usage),
        created_at: Utc::now(),
    })
    .expect("insert message");
}

#[test]
fn stored_context_tokens_wins_and_external_rows_without_it_are_unknown() {
    let db = Database::open_in_memory().expect("db");
    db.insert_project(&ProjectRecord {
        id: "stats".into(),
        path: "/tmp/stats".into(),
        name: "stats".into(),
        created_at: Utc::now(),
    })
    .expect("project");
    let summed = TokenUsage {
        input_tokens: 8,
        cache_read_tokens: 753_149,
        cache_write_tokens: 3_952,
        ..TokenUsage::default()
    };
    // External engine: legacy row has no context size, a new row does.
    let external = seed_session(&db);
    db.set_last_engine(&external, "claude_code").expect("engine");
    add_usage(&db, external, summed);
    assert_eq!(db.session_message_stats().expect("stats")[&external].context_tokens, None);
    add_usage(&db, external, TokenUsage { context_tokens: Some(150_000), ..summed });
    assert_eq!(db.session_message_stats().expect("stats")[&external].context_tokens, Some(150_000));
    // Native session: a legacy single-call row falls back to its input.
    let native = seed_session(&db);
    add_usage(&db, native, TokenUsage { input_tokens: 42_000, ..TokenUsage::default() });
    assert_eq!(db.session_message_stats().expect("stats")[&native].context_tokens, Some(42_000));
}

#[test]
fn context_window_comes_from_newest_row_that_has_one() {
    let db = Database::open_in_memory().expect("db");
    db.insert_project(&ProjectRecord {
        id: "stats".into(),
        path: "/tmp/stats".into(),
        name: "stats".into(),
        created_at: Utc::now(),
    })
    .expect("project");
    let sid = seed_session(&db);
    add_usage(&db, sid, TokenUsage { input_tokens: 1, context_window: Some(1_000_000), ..TokenUsage::default() });
    add_usage(&db, sid, TokenUsage { input_tokens: 2, ..TokenUsage::default() });
    assert_eq!(db.session_message_stats().expect("stats")[&sid].context_window, Some(1_000_000));
}
