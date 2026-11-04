use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use mahcode_agent::WatchdogSettings;
use mahcode_core::{Message, Session};

use crate::db::{ProjectRecord, SessionStopSource};
use crate::routes::AppState;
use crate::{Database, TranscriptManager};

use super::{WatchdogCompactValidation, watchdog_compact_is_current};

#[test]
fn queued_watchdog_compact_rejects_stale_epoch_config_and_manual_stop() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("project");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "watch for drift").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "watchdog-compact-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "watchdog compact".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("Code", &project.id, None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.insert_message(&Message::user(session_id, "original work")).unwrap();
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let validation = WatchdogCompactValidation { epoch: 1, expected_settings: settings };
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::new(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 0,
        event_bus: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    };

    assert!(watchdog_compact_is_current(&state, session_id, &validation));
    db.set_stop_latch(&session_id, SessionStopSource::ManualUser).unwrap();
    assert!(!watchdog_compact_is_current(&state, session_id, &validation));
    db.clear_stop_latch(&session_id).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "changed policy").unwrap();
    assert!(!watchdog_compact_is_current(&state, session_id, &validation));
    std::fs::write(project_root.join(".mc/watchdog.md"), "watch for drift").unwrap();
    db.insert_message(&Message::user(session_id, "new explicit user activity")).unwrap();
    assert!(!watchdog_compact_is_current(&state, session_id, &validation));
}
