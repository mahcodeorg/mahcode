use chrono::{Duration, Utc};
use mahcode_core::{Message, Session, SessionId};
use rusqlite::params;

use crate::ProjectRecord;
use crate::db::Database;
use crate::db_memories::{
    MemoryEvidence, MemoryFilter, MemoryKind, MemoryPatch, MemoryScope, MemorySource,
    MemoryStatus, NewMemory, ReflectionRunCounters, ReflectionRunStatus, ReflectionTrigger,
    sanitize_fts_query,
};

fn seed_project(db: &Database, id: &str, path: &str) {
    db.insert_project(&ProjectRecord {
        id: id.into(),
        path: path.into(),
        name: id.into(),
        created_at: Utc::now(),
    })
    .unwrap();
}

fn new_mem(scope: MemoryScope, project_id: Option<&str>, content: &str) -> NewMemory {
    NewMemory {
        scope,
        project_id: project_id.map(str::to_string),
        kind: MemoryKind::ProjectFact,
        content: content.to_string(),
        evidence_json: "[]".to_string(),
        confidence: 0.7,
        status: MemoryStatus::Active,
        source: MemorySource::Reflection,
    }
}

#[test]
fn migration_creates_tables_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mem.db");
    let db = Database::open(&path).unwrap();
    {
        let conn = db.lock();
        for table in ["memories", "memories_fts", "session_reflections", "reflection_runs"] {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "missing table {table}");
        }
    }
    drop(db);
    Database::open(&path).expect("reopen migration is idempotent");
}

#[test]
fn crud_update_confirm_delete_and_fts_sync() {
    let db = Database::open_in_memory().unwrap();
    seed_project(&db, "p1", "/tmp/mem-p1");

    // Scope/project_id validation
    assert!(
        db.insert_memory(new_mem(MemoryScope::Global, Some("p1"), "bad"))
            .is_err()
    );
    assert!(
        db.insert_memory(new_mem(MemoryScope::Project, None, "bad"))
            .is_err()
    );

    let created = db
        .insert_memory(new_mem(MemoryScope::Project, Some("p1"), "uses cargo nextest"))
        .unwrap();
    assert_eq!(created.confirm_count, 1);
    assert_eq!(db.get_memory(&created.id).unwrap().unwrap().id, created.id);

    // Update content & check FTS sync
    let updated = db
        .update_memory(
            &created.id,
            MemoryPatch {
                content: Some("uses cargo workspace clippy".into()),
                kind: Some(MemoryKind::Tooling),
                confidence: Some(0.9),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(updated.kind, MemoryKind::Tooling);
    assert!(db.search_memories("nextest", Some("p1"), 10).unwrap().is_empty());
    assert_eq!(db.search_memories("clippy", Some("p1"), 10).unwrap().len(), 1);

    // Confirm appends evidence and bumps count
    let confirmed = db
        .confirm_memory(
            &created.id,
            Some(MemoryEvidence {
                session_id: "s1".into(),
                note: "ran clippy".into(),
            }),
        )
        .unwrap()
        .unwrap();
    assert_eq!(confirmed.confirm_count, 2);
    let ev: Vec<MemoryEvidence> = serde_json::from_str(&confirmed.evidence_json).unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].note, "ran clippy");

    // Delete removes row and FTS entry
    assert!(db.delete_memory(&created.id).unwrap());
    assert!(!db.delete_memory(&created.id).unwrap());
    assert!(db.get_memory(&created.id).unwrap().is_none());
    assert!(db.search_memories("clippy", Some("p1"), 10).unwrap().is_empty());
}

#[test]
fn list_memories_orders_pinned_first_and_filters() {
    let db = Database::open_in_memory().unwrap();
    seed_project(&db, "p1", "/tmp/mem-list-1");
    seed_project(&db, "p2", "/tmp/mem-list-2");

    let mut m_low = new_mem(MemoryScope::Global, None, "global low");
    m_low.confidence = 0.4;
    let low = db.insert_memory(m_low).unwrap();

    let mut m_high = new_mem(MemoryScope::Project, Some("p1"), "p1 high");
    m_high.confidence = 0.95;
    let high = db.insert_memory(m_high).unwrap();

    let mut m_pinned = new_mem(MemoryScope::Project, Some("p1"), "p1 pinned");
    m_pinned.confidence = 0.2;
    m_pinned.status = MemoryStatus::Pinned;
    let pinned = db.insert_memory(m_pinned).unwrap();

    let mut m_other = new_mem(MemoryScope::Project, Some("p2"), "p2 active");
    m_other.confidence = 0.99;
    db.insert_memory(m_other).unwrap();

    let list = db
        .list_memories(&MemoryFilter {
            project_id: Some("p1".into()),
            include_global: true,
            statuses: vec![MemoryStatus::Active, MemoryStatus::Pinned],
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec![pinned.id.as_str(), high.id.as_str(), low.id.as_str()]);

    let p1_only = db
        .list_memories(&MemoryFilter {
            project_id: Some("p1".into()),
            include_global: false,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(p1_only.len(), 2);
}

#[test]
fn search_memories_sanitizes_queries_and_scopes() {
    let db = Database::open_in_memory().unwrap();
    seed_project(&db, "p1", "/tmp/mem-s1");
    seed_project(&db, "p2", "/tmp/mem-s2");

    db.insert_memory(new_mem(MemoryScope::Global, None, "prefer rustfmt defaults"))
        .unwrap();
    db.insert_memory(new_mem(MemoryScope::Project, Some("p1"), "p1 uses rustfmt"))
        .unwrap();
    db.insert_memory(new_mem(MemoryScope::Project, Some("p2"), "p2 uses rustfmt"))
        .unwrap();

    let mut sup = new_mem(MemoryScope::Global, None, "old rustfmt rule");
    sup.status = MemoryStatus::Superseded;
    db.insert_memory(sup).unwrap();

    // Adversarial FTS syntax characters must not fail
    assert_eq!(sanitize_fts_query("--- () \"\" *"), "");
    assert!(
        db.search_memories("rustfmt OR (NOT): \"defaults\" /foo*", Some("p1"), 10)
            .is_ok()
    );
    let hits = db
        .search_memories("rustfmt \"defaults\"", Some("p1"), 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].content, "prefer rustfmt defaults");

    // Empty / punctuation-only falls back to list_memories (global + p1, active+pinned)
    let fallback = db.search_memories("---", Some("p1"), 10).unwrap();
    assert_eq!(fallback.len(), 2);
}

#[test]
fn sessions_pending_reflection_filters_and_timestamp_units() {
    let db = Database::open_in_memory().unwrap();
    seed_project(&db, "p1", "/tmp/mem-refl");
    let now = Utc::now();
    let old = now - Duration::hours(3);

    // 1. Eligible parent session (microseconds via insert_message)
    let s_ok = Session::new("coder", "p1", None);
    db.insert_session(&s_ok).unwrap();
    let mut msg_ok = Message::user(s_ok.id, "hello");
    msg_ok.created_at = old;
    db.insert_message(&msg_ok).unwrap();

    // 2. Child session (excluded)
    let s_child = Session::new("coder", "p1", Some(s_ok.id));
    db.insert_session(&s_child).unwrap();
    let mut msg_child = Message::user(s_child.id, "child");
    msg_child.created_at = old;
    db.insert_message(&msg_child).unwrap();

    // 3. Automation session (excluded)
    let s_auto = Session::new("coder", "p1", None);
    db.insert_session(&s_auto).unwrap();
    db.set_session_automation(&s_auto.id, "auto-1").unwrap();
    let mut msg_auto = Message::user(s_auto.id, "auto");
    msg_auto.created_at = old;
    db.insert_message(&msg_auto).unwrap();

    // 4. Too recent session (excluded)
    let s_recent = Session::new("coder", "p1", None);
    db.insert_session(&s_recent).unwrap();
    db.insert_message(&Message::user(s_recent.id, "fresh")).unwrap();

    // 5. Legacy seconds-unit message timestamp (eligible)
    let s_sec = Session::new("coder", "p1", None);
    db.insert_session(&s_sec).unwrap();
    db.lock()
        .execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES (?1, ?2, 'user', 'legacy', ?3)",
            params![uuid::Uuid::new_v4(), s_sec.id.0, old.timestamp()],
        )
        .unwrap();

    let idle_before = now - Duration::minutes(60);
    let pending = db.sessions_pending_reflection(idle_before, 10).unwrap();
    let pending_ids: Vec<SessionId> = pending.iter().map(|p| p.session_id).collect();
    assert_eq!(pending_ids.len(), 2);
    assert!(pending_ids.contains(&s_ok.id));
    assert!(pending_ids.contains(&s_sec.id));

    // Mark s_ok reflected -> excluded until a newer message arrives
    let ok_entry = pending.iter().find(|p| p.session_id == s_ok.id).unwrap();
    db.mark_session_reflected(s_ok.id, ok_entry.last_message_at, Some("run-1"))
        .unwrap();
    let pending_after = db.sessions_pending_reflection(idle_before, 10).unwrap();
    assert_eq!(pending_after.len(), 1);
    assert_eq!(pending_after[0].session_id, s_sec.id);

    // Newer message (still before idle_before) makes s_ok pending again
    let mut msg_newer = Message::user(s_ok.id, "follow-up");
    msg_newer.created_at = old + Duration::minutes(10);
    db.insert_message(&msg_newer).unwrap();
    let pending_again = db.sessions_pending_reflection(idle_before, 10).unwrap();
    assert_eq!(pending_again.len(), 2);
}

#[test]
fn reflection_runs_and_stale_recovery() {
    let db = Database::open_in_memory().unwrap();
    let r1 = db
        .start_reflection_run(ReflectionTrigger::Manual, "test-model")
        .unwrap();
    let r2 = db
        .start_reflection_run(ReflectionTrigger::Schedule, "test-model")
        .unwrap();

    assert!(
        db.finish_reflection_run(
            &r1.id,
            ReflectionRunStatus::Succeeded,
            ReflectionRunCounters {
                sessions_seen: 3,
                added: 2,
                updated: 1,
                superseded: 0,
            },
            Some(100),
            Some(50),
            None,
        )
        .unwrap()
    );

    // r2 is still 'running' -> fail_stale_running_runs marks only r2 as failed
    let recovered = db.fail_stale_running_runs().unwrap();
    assert_eq!(recovered, 1);

    let runs = db.list_reflection_runs(10).unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].id, r2.id);
    assert_eq!(runs[0].status, ReflectionRunStatus::Failed);
    assert!(runs[0].error.is_some());
    assert_eq!(runs[1].id, r1.id);
    assert_eq!(runs[1].status, ReflectionRunStatus::Succeeded);
    assert_eq!(runs[1].added, 2);
    assert_eq!(runs[1].input_tokens, Some(100));
}
