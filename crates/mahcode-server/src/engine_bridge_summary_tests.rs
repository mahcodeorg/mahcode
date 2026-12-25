//! Unit tests for `engine_bridge_summary.rs`.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;

use super::resolve_bridge_model;
use crate::db::ProjectRecord;
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::routes::{AppState, ConfiguredModel};
use crate::{Database, TranscriptManager};

fn test_state(
    project_root: &std::path::Path,
    default_model: Option<&str>,
    extra_models: &[(&str, Option<&str>)],
) -> AppState {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "proj-1".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "demo".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let transcript_mgr = Arc::new(TranscriptManager::new(project_root.join(".transcripts")));
    let mut models = BTreeMap::new();
    for (id, name) in extra_models {
        models.insert(
            (*id).to_string(),
            ConfiguredModel {
                name: name.map(str::to_string),
                context_window_tokens: None,
                vision: None,
            },
        );
    }
    AppState {
        db,
        transcript_mgr,
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models,
        discovered_models: Arc::default(),
        default_model: default_model.map(str::to_string),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    }
}

#[test]
fn resolve_bridge_model_skips_external_pref_and_falls_back_to_native_default() {
    // Engine models must be skipped for being CLI models, not for being absent.
    let _engines = crate::engine_test_support::AssumeEnginesInstalled::new();
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(
        dir.path(),
        Some("wirellm/main"),
        &[
            ("wirellm/main", Some("Main")),
            ("wirellm/fast", Some("Fast")),
            ("claude-code/opus", Some("Opus")),
        ],
    );

    // No pref -> default native model
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // Native handoff pref (step 3) -> uses handoff pref
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "wirellm/fast").unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/fast"));

    // External handoff pref -> falls back to default native model
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "claude-code/opus").unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // Unavailable handoff pref -> falls back to default native model
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "wirellm/missing").unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // Native migration_summary_model pref (step 2) beats handoff pref (step 3)
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "wirellm/fast").unwrap();
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "wirellm/main")
        .unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // External or unavailable step 2 falls back to step 3
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "claude-code/opus")
        .unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/fast"));
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "wirellm/missing")
        .unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/fast"));

    // Per-session migration_summary_model (step 1) beats step 2 and step 3
    let session = mahcode_core::Session::new("coder", "proj-1", None);
    state.db.insert_session(&session).unwrap();
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "wirellm/main")
        .unwrap();
    state
        .db
        .set_migration_summary_model(&session.id, Some("wirellm/fast"))
        .unwrap();
    let rec = state.db.get_session(&session.id).unwrap().unwrap();
    assert_eq!(resolve_bridge_model(&state, Some(&rec)).as_deref(), Some("wirellm/fast"));

    // External or unavailable step 1 falls back to step 2
    for bad in ["claude-code/opus", "wirellm/missing"] {
        state
            .db
            .set_migration_summary_model(&session.id, Some(bad))
            .unwrap();
        let rec = state.db.get_session(&session.id).unwrap().unwrap();
        assert_eq!(resolve_bridge_model(&state, Some(&rec)).as_deref(), Some("wirellm/main"));
    }

    // External default too -> None
    let external_only = test_state(
        dir.path(),
        Some("antigravity/gemini"),
        &[("antigravity/gemini", Some("Gemini"))],
    );
    assert!(resolve_bridge_model(&external_only, None).is_none());
}
