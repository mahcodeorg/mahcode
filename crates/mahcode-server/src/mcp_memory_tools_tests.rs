use chrono::Utc;
use mahcode_core::{Session, SessionId};
use serde_json::{Map, Value, json};

use super::{call, tools_catalog};
use crate::automation_test_support::{PROJECT, harness};
use crate::db::ProjectRecord;
use crate::db_memories::{MemoryKind, MemoryScope, MemorySource, MemoryStatus, NewMemory};
use crate::memory_settings::ReflectionSettings;

fn args(val: Value) -> Map<String, Value> {
    val.as_object().unwrap().clone()
}

fn create_session(state: &crate::AppState, project_id: &str) -> SessionId {
    let session = Session::new("Code", project_id, None);
    state.db.insert_session(&session).unwrap();
    session.id
}

#[test]
fn catalog_and_calls_are_gated_by_expose_to_agents() {
    let h = harness();
    assert_eq!(tools_catalog(&h.state).len(), 2);

    let mut s = ReflectionSettings::load(&h.state.db);
    s.expose_to_agents = false;
    s.save(&h.state.db).unwrap();

    assert!(tools_catalog(&h.state).is_empty());
    let res = call(
        &h.state,
        "memory_search",
        &args(json!({ "query": "rust" })),
    )
    .unwrap();
    assert!(res.is_err());

    let res_rem = call(
        &h.state,
        "memory_remember",
        &args(json!({ "content": "test" })),
    )
    .unwrap();
    assert!(res_rem.is_err());
}

#[test]
fn project_resolution_via_session_id_directory_subpath_and_unknown_global() {
    let h = harness();
    let sid = create_session(&h.state, PROJECT);

    h.state
        .db
        .insert_project(&ProjectRecord {
            id: "other-proj".into(),
            path: "/tmp/other-proj".into(),
            name: "other".into(),
            created_at: Utc::now(),
        })
        .unwrap();

    let proj_mem = h
        .state
        .db
        .insert_memory(NewMemory {
            scope: MemoryScope::Project,
            project_id: Some(PROJECT.into()),
            kind: MemoryKind::ProjectFact,
            content: "Project uses Rust 2024 edition".into(),
            evidence_json: "[]".into(),
            confidence: 0.9,
            status: MemoryStatus::Active,
            source: MemorySource::User,
        })
        .unwrap();
    let global_mem = h
        .state
        .db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::UserPreference,
            content: "Prefer Rust 2024 idioms globally".into(),
            evidence_json: "[]".into(),
            confidence: 0.9,
            status: MemoryStatus::Active,
            source: MemorySource::User,
        })
        .unwrap();

    // 1. session_id resolves PROJECT
    let via_sid = call(
        &h.state,
        "memory_search",
        &args(json!({ "query": "Rust", "session_id": sid.to_string() })),
    )
    .unwrap()
    .unwrap();
    let ids: Vec<&str> = via_sid["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&proj_mem.id.as_str()));
    assert!(ids.contains(&global_mem.id.as_str()));

    // 2. directory inside project path resolves PROJECT
    let subdir = h.dir.path().join("crates/mahcode-server");
    std::fs::create_dir_all(&subdir).unwrap();
    let via_dir = call(
        &h.state,
        "memory_search",
        &args(json!({ "query": "Rust", "directory": subdir.to_string_lossy() })),
    )
    .unwrap()
    .unwrap();
    let dir_ids: Vec<&str> = via_dir["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(dir_ids.contains(&proj_mem.id.as_str()));
    assert!(dir_ids.contains(&global_mem.id.as_str()));

    // 3. unknown directory -> global only
    let via_unknown = call(
        &h.state,
        "memory_search",
        &args(json!({ "query": "Rust", "directory": "/nonexistent/nowhere" })),
    )
    .unwrap()
    .unwrap();
    let unk_ids: Vec<&str> = via_unknown["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(!unk_ids.contains(&proj_mem.id.as_str()));
    assert!(unk_ids.contains(&global_mem.id.as_str()));

    // 4. memory_remember dedupes and defaults to global when no project resolved
    let rem1 = call(
        &h.state,
        "memory_remember",
        &args(json!({ "content": "Always run clippy", "kind": "tooling" })),
    )
    .unwrap()
    .unwrap();
    assert_eq!(rem1["deduped"], false);
    assert_eq!(rem1["memory"]["scope"], "global");

    let rem2 = call(
        &h.state,
        "memory_remember",
        &args(json!({ "content": "  always run CLIPPY ", "kind": "tooling" })),
    )
    .unwrap()
    .unwrap();
    assert_eq!(rem2["deduped"], true);
    assert_eq!(rem2["memory"]["confirm_count"], 2);
}
