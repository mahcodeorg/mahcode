//! Unit tests for `db_engine_bindings.rs`.

use chrono::{Duration, Utc};
use mahcode_core::{Session, SessionId};
use tempfile::tempdir;

use super::{Database, ProjectRecord};

fn open_test_db() -> (tempfile::TempDir, Database, SessionId) {
    let dir = tempdir().expect("temp dir creates");
    let db = Database::open(dir.path().join("bindings.sqlite")).expect("db opens");
    db.insert_project(&ProjectRecord {
        id: "proj".into(),
        path: "/tmp/bindings".into(),
        name: "bindings".into(),
        created_at: Utc::now(),
    })
    .expect("project inserts");
    let session_id = db
        .insert_session(&Session::new("Code", "proj", None))
        .expect("session inserts");
    (dir, db, session_id)
}

#[test]
fn upsert_and_read_back_preserves_model_and_sync() {
    let (_dir, db, session_id) = open_test_db();
    assert_eq!(db.engine_binding(&session_id, "antigravity").unwrap(), None);

    db.bind_engine_conversation(&session_id, "antigravity", "conv-1")
        .unwrap();
    let binding = db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .expect("binding exists");
    assert_eq!(binding.conversation_id, "conv-1");
    assert_eq!(binding.model, None);
    assert_eq!(binding.synced_at, None);

    db.establish_engine_identity(&session_id, "antigravity", "antigravity/gemini-pro")
        .unwrap();
    let stamped = db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .unwrap();
    assert_eq!(stamped.model.as_deref(), Some("antigravity/gemini-pro"));
    assert!(stamped.synced_at.is_some());

    // Re-binding conversation_id updates conversation_id but leaves model & synced_at untouched.
    db.bind_engine_conversation(&session_id, "antigravity", "conv-2")
        .unwrap();
    let updated = db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .unwrap();
    assert_eq!(updated.conversation_id, "conv-2");
    assert_eq!(updated.model, stamped.model);
    assert_eq!(updated.synced_at, stamped.synced_at);
}

#[test]
fn two_engines_on_one_session_stay_independent() {
    let (_dir, db, session_id) = open_test_db();

    db.bind_engine_conversation(&session_id, "antigravity", "agy-1")
        .unwrap();
    db.establish_engine_identity(&session_id, "antigravity", "antigravity/hydrogen")
        .unwrap();

    db.bind_engine_conversation(&session_id, "codex", "thr-1")
        .unwrap();
    db.establish_engine_identity(&session_id, "codex", "codex/gpt-5")
        .unwrap();

    let agy = db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .unwrap();
    let codex = db.engine_binding(&session_id, "codex").unwrap().unwrap();
    assert_eq!(agy.conversation_id, "agy-1");
    assert_eq!(agy.model.as_deref(), Some("antigravity/hydrogen"));
    assert_eq!(codex.conversation_id, "thr-1");
    assert_eq!(codex.model.as_deref(), Some("codex/gpt-5"));
    assert_eq!(db.engine_binding(&session_id, "claude_code").unwrap(), None);
}

#[test]
fn establish_engine_identity_noop_when_unbound() {
    let (_dir, db, session_id) = open_test_db();
    db.establish_engine_identity(&session_id, "claude_code", "claude-code/opus")
        .expect("unbound establish is a no-op Ok");
    assert_eq!(db.engine_binding(&session_id, "claude_code").unwrap(), None);
}

#[test]
fn touch_engine_sync_only_moves_forward() {
    let (_dir, db, session_id) = open_test_db();
    db.bind_engine_conversation(&session_id, "antigravity", "agy-1")
        .unwrap();

    let t1 = Utc::now() - Duration::minutes(10);
    let t2 = t1 + Duration::minutes(5);
    let t3 = t2 + Duration::minutes(1);

    db.touch_engine_sync(&session_id, "antigravity", t2)
        .unwrap();
    assert_eq!(
        db.engine_binding(&session_id, "antigravity")
            .unwrap()
            .unwrap()
            .synced_at
            .map(|t| t.timestamp_micros()),
        Some(t2.timestamp_micros())
    );

    // Older timestamp does not move synced_at backwards.
    db.touch_engine_sync(&session_id, "antigravity", t1)
        .unwrap();
    assert_eq!(
        db.engine_binding(&session_id, "antigravity")
            .unwrap()
            .unwrap()
            .synced_at
            .map(|t| t.timestamp_micros()),
        Some(t2.timestamp_micros())
    );

    // Newer timestamp advances synced_at without touching model.
    db.touch_engine_sync(&session_id, "antigravity", t3)
        .unwrap();
    let binding = db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .unwrap();
    assert_eq!(
        binding.synced_at.map(|t| t.timestamp_micros()),
        Some(t3.timestamp_micros())
    );
    assert_eq!(binding.model, None);
}

#[test]
fn clear_engine_bindings_removes_all_engines_for_session() {
    let (_dir, db, session_id) = open_test_db();
    db.bind_engine_conversation(&session_id, "antigravity", "agy-1")
        .unwrap();
    db.bind_engine_conversation(&session_id, "codex", "thr-1")
        .unwrap();

    db.clear_engine_bindings(&session_id).unwrap();
    assert_eq!(db.engine_binding(&session_id, "antigravity").unwrap(), None);
    assert_eq!(db.engine_binding(&session_id, "codex").unwrap(), None);
}
