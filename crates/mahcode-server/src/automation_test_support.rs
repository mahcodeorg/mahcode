//! Shared fixtures for automation tests.

use std::sync::Arc;

use chrono::Utc;
use tempfile::TempDir;

use crate::{AppState, Database, ProjectRecord, TranscriptManager};

pub(crate) const PROJECT: &str = "auto-project";

/// Daemon state with one project whose path is a real temp directory and no
/// configured models (agent turns fail fast without network access).
pub(crate) struct Harness {
    pub state: AppState,
    pub dir: TempDir,
}

pub(crate) fn harness() -> Harness {
    // Stored project paths are canonical, and `$TMPDIR` may be a symlink (macOS).
    let dir = TempDir::new_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.insert_project(&ProjectRecord {
        id: PROJECT.into(),
        path: dir.path().to_string_lossy().into_owned(),
        name: "auto".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join(".transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Harness { state, dir }
}

/// Minimal valid create input as a JSON object.
pub(crate) fn input(schedule: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    serde_json::json!({
        "name": "Nightly report",
        "project_id": PROJECT,
        "prompt": "Summarize yesterday's commits",
        "schedule": schedule,
    })
    .as_object()
    .unwrap()
    .clone()
}
