use super::*;

#[test]
fn project_compaction_snapshot_uses_session_model_window_and_project_config() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("project-settings");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    let config = project_root.join(".mc/compact.md");
    std::fs::write(
        &config,
        "---\nmodel: compact/synthesis-model\ncontext_limit: 42000\n---\nKeep durable decisions.\n",
    )
    .unwrap();

    let db = Database::open_in_memory().unwrap();
    let project_id = "project-settings-id";
    db.insert_project(&ProjectRecord {
        id: project_id.into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "project-settings".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session = Session::new("Project settings", project_id, None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    let mut state = app_state(
        db,
        &directory,
        Arc::new(CountingProvider(AtomicUsize::new(0))),
    );
    state.default_model = Some("session/active-model".into());
    state.models.insert(
        "session/active-model".into(),
        crate::routes::ConfiguredModel {
            name: None,
            context_window_tokens: Some(128_000),
            vision: None,
        },
    );
    state.models.insert(
        "compact/synthesis-model".into(),
        crate::routes::ConfiguredModel {
            name: None,
            context_window_tokens: Some(64_000),
            vision: None,
        },
    );

    assert!(matches!(
        super::super::compaction_settings_event(&state, session_id),
        SystemEvent::ProjectCompactionSettings {
            session_id: actual,
            model: Some(model),
            context_limit: Some(42_000),
            session_model_context_window: Some(128_000),
            custom_prompt: true,
            settings_valid: true,
        } if actual == session_id && model == "compact/synthesis-model"
    ));

    std::fs::write(&config, "---\ncontext_limit: many\n---\n").unwrap();
    assert!(matches!(
        super::super::compaction_settings_event(&state, session_id),
        SystemEvent::ProjectCompactionSettings {
            session_model_context_window: Some(128_000),
            settings_valid: false,
            ..
        }
    ));
}
