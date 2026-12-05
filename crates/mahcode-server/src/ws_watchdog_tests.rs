//! WebSocket watchdog opt-in tests (sibling of `ws_tests`).

use super::*;

#[tokio::test]
async fn watchdog_toggle_sets_session_opt_in_without_rewriting_the_project_file() {
    let (state, _bus) = test_state();
    let workspace = tempfile::tempdir().unwrap();
    let project_id = "project-watchdog-toggle";
    state
        .db
        .insert_project(&ProjectRecord {
            id: project_id.into(),
            path: workspace.path().to_string_lossy().into_owned(),
            name: "watchdog toggle".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let file = workspace.path().join(".mc/watchdog.md");
    std::fs::create_dir_all(workspace.path().join(".mc")).unwrap();
    std::fs::write(
        &file,
        "---\nenabled: true\ncontext_messages: 7\n# frequency: 600\n---\nKeep this policy body.\n",
    )
    .unwrap();
    let session = Session::new("Code", project_id, None);
    let session_id = session.id;
    state.db.insert_session(&session).unwrap();
    let db = Arc::clone(&state.db);

    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(session_id),
        })
        .unwrap(),
    )
    .await;
    let ack: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(ack, ServerMessage::Subscribed { session_id: Some(id) } if id == session_id));
    let watchdog_status: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    // The project file enables the watchdog, but this brand-new session has not
    // opted in yet, so it is available-but-off for the session.
    assert!(matches!(
        watchdog_status,
        ServerMessage::Event(SystemEvent::WatchdogStatus { session_id: id, enabled: false, available: true, .. })
            if id == session_id
    ));
    let compaction_settings: ServerMessage =
        serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(
        compaction_settings,
        ServerMessage::Event(SystemEvent::ProjectCompactionSettings {
            session_id: id,
            settings_valid: true,
            ..
        }) if id == session_id
    ));

    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::SetWatchdogEnabled {
            session_id,
            enabled: true,
        })
        .unwrap(),
    )
    .await;
    let enabled: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(
        matches!(enabled, ServerMessage::Event(SystemEvent::WatchdogStatus {
        session_id: id, enabled: true, available: true, .. }) if id == session_id)
    );
    // Opting in never rewrites the shared project policy file.
    assert!(db.session_watchdog_enabled(&session_id).unwrap(), "the session is opted in");
    let original = std::fs::read_to_string(&file).unwrap();

    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::SetWatchdogEnabled {
            session_id,
            enabled: false,
        })
        .unwrap(),
    )
    .await;
    let disabled: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(
        matches!(disabled, ServerMessage::Event(SystemEvent::WatchdogStatus {
        session_id: id, enabled: false, available: true, .. }) if id == session_id)
    );
    assert!(!db.session_watchdog_enabled(&session_id).unwrap());
    let preserved = std::fs::read_to_string(file).unwrap();
    assert_eq!(preserved, original, "the project file keeps its enablement and policy body");
    assert!(preserved.contains("enabled: true"));
    assert!(preserved.contains("context_messages: 7"));
    assert!(preserved.contains("# frequency: 600"));
    assert!(preserved.contains("Keep this policy body."));
}

#[tokio::test]
async fn watchdog_status_without_project_file_is_unavailable() {
    let (state, _bus) = test_state();
    let workspace = tempfile::tempdir().unwrap();
    let project_id = "project-watchdog-missing-file";
    state
        .db
        .insert_project(&ProjectRecord {
            id: project_id.into(),
            path: workspace.path().to_string_lossy().into_owned(),
            name: "watchdog missing file".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("Code", project_id, None);
    let session_id = session.id;
    state.db.insert_session(&session).unwrap();
    state.db.set_session_watchdog_enabled(&session_id, true).unwrap();

    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(session_id),
        })
        .unwrap(),
    )
    .await;
    let _ack: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    let status: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(
        status,
        ServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: id,
            enabled: false,
            available: false,
            ..
        }) if id == session_id
    ));
    assert!(!workspace.path().join(".mc").exists(), "no project files are created");
}
