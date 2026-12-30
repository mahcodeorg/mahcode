use super::fixtures::*;
use mahcode_app::model::{api::Client, layout::create_default_session_layout, source::Source};

#[test]
fn two_quick_presses_both_fail_rollback_to_last_confirmed() {
    let err = r#"{"error":"boom","message":"server down"}"#.to_owned();
    let server = FixtureServer::start(vec![
        (500, err.clone()),
        (500, err.clone()),
        (500, err.clone()),
        (500, err.clone()),
        (500, err.clone()),
        (500, err.clone()),
        (500, err.clone()),
        (500, err),
    ]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![session("s1", "Confirmed", "w1")],
        two_workspaces(),
        &server.base_url,
    );

    // Read: false -> true -> false (both fail) => lands on false
    state.toggle_read_session("s1");
    state.toggle_read_session("s1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert!(!state.overview.store.session("s1").unwrap().unread);
    assert!(
        state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Could not update read state")
    );

    // Archive: None -> Some -> None (both fail) => lands on None
    state.toggle_archive_session("s1");
    state.toggle_archive_session("s1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert!(
        state
            .overview
            .store
            .session("s1")
            .unwrap()
            .archived_at
            .is_none()
    );
    assert!(
        state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Could not unarchive session")
    );

    // Rename: "Confirmed" -> "One" -> "Two" (both fail) => lands on "Confirmed"
    state.rename_session("s1", "One");
    state.rename_session("s1", "Two");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert_eq!(
        state.overview.store.session("s1").unwrap().title.as_deref(),
        Some("Confirmed")
    );
    assert!(
        state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Could not rename session")
    );

    // Move: "w1" -> "w2" -> "w1" (both fail) => lands on "w1"
    state.move_session_to_workspace("s1", "w2");
    state.move_session_to_workspace("s1", "w1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert_eq!(
        state
            .overview
            .store
            .session("s1")
            .unwrap()
            .workspace_id
            .as_deref(),
        Some("w1")
    );
    assert!(
        state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Could not move session")
    );
}

#[test]
fn refused_delete_preserves_draft_attachment_tab_and_pin() {
    use mahcode_app::model::composer_attachments::{
        AttachmentKind, ChatAttachments, ComposerAttachment, UploadPhase,
    };
    use mahcode_app::model::sidebar::types::PinnedTabItem;
    use std::path::PathBuf;

    let err = r#"{"error":"session_running","message":"Stop the session first"}"#.to_owned();
    let server = FixtureServer::start(vec![(409, err)]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![session("s1", "Running", "w1"), session("s2", "Other", "w1")],
        two_workspaces(),
        &server.base_url,
    );

    state.layout = Some(create_default_session_layout("s1", "tab-s1", "group-1", 1));
    state.sidebar.store.ui_state.pinned_tabs = vec![PinnedTabItem {
        id: "pin:session:s1".into(),
        kind: Some("session".into()),
        target: Some("s1".into()),
        title: Some("Running".into()),
        workspace_id: Some("w1".into()),
        project_id: Some("p1".into()),
        extra: Default::default(),
    }];
    state.draft = rune::TextEdit::new("unsent message");
    state.attachments.insert(
        "s1".into(),
        ChatAttachments {
            items: vec![ComposerAttachment {
                id: "att-1".into(),
                name: "note.txt".into(),
                size: 12,
                kind: AttachmentKind::File {
                    path: Some(PathBuf::from("/tmp/note.txt")),
                    bytes: None,
                    mime: "text/plain".into(),
                },
                upload_id: None,
                phase: UploadPhase::Ready,
                progress: 1.0,
                stored: None,
            }],
            errors: Vec::new(),
        },
    );

    state.delete_session_now("s1");
    run_one_request(&source, &rx, &mut state);

    assert!(state.overview.store.session("s1").is_some());
    assert_eq!(state.draft.text, "unsent message");
    assert_eq!(
        state.attachments.get("s1").map(|a| a.items.len()),
        Some(1),
        "attachments must survive a refused delete"
    );
    assert_eq!(
        state.managed_session_id(),
        Some("s1"),
        "open tab must survive a refused delete"
    );
    assert_eq!(
        state.sidebar.store.ui_state.pinned_tabs.len(),
        1,
        "pinned tab must survive a refused delete"
    );
}

#[test]
fn first_succeeds_second_fails_rollback_for_all_five_actions() {
    let err = r#"{"error":"boom","message":"server down"}"#.to_owned();
    let server = FixtureServer::start(vec![
        // read: Ok, Err
        (200, "{}".into()),
        (500, err.clone()),
        // pin: Ok, Err
        (200, serde_json::json!({"id":"s1","title":"Confirmed","project_id":"p1","workspace_id":"w1","pinned_at":"2026-12-30T12:00:00Z","status":"idle"}).to_string()),
        (500, err.clone()),
        // rename: Ok, Err
        (200, serde_json::json!({"id":"s1","title":"First","project_id":"p1","workspace_id":"w1","pinned_at":"2026-12-30T12:00:00Z","status":"idle"}).to_string()),
        (500, err.clone()),
        // archive: Ok, Err
        (200, serde_json::json!({"id":"s1","title":"First","project_id":"p1","workspace_id":"w1","pinned_at":"2026-12-30T12:00:00Z","archived_at":"2026-12-30T12:01:00Z","status":"idle"}).to_string()),
        (500, err.clone()),
        // move: Ok, Err
        (200, serde_json::json!({"id":"s1","title":"First","project_id":"p1","workspace_id":"w2","pinned_at":"2026-12-30T12:00:00Z","archived_at":"2026-12-30T12:01:00Z","status":"idle"}).to_string()),
        (500, err),
    ]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![session("s1", "Confirmed", "w1")],
        two_workspaces(),
        &server.base_url,
    );

    // 1. Read: false -> true (Ok) -> false (Err) => must land on true
    state.toggle_read_session("s1");
    state.toggle_read_session("s1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert!(
        state.overview.store.session("s1").unwrap().unread,
        "read rollback must land on first confirmed (unread=true)"
    );

    // 2. Pin: None -> Some (Ok) -> None (Err) => must land on Some
    state.toggle_pin_session("s1");
    state.toggle_pin_session("s1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert!(
        state
            .overview
            .store
            .session("s1")
            .unwrap()
            .pinned_at
            .is_some()
    );

    // 3. Rename: Confirmed -> First (Ok) -> Second (Err) => must land on First
    state.rename_session("s1", "First");
    state.rename_session("s1", "Second");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert_eq!(
        state.overview.store.session("s1").unwrap().title.as_deref(),
        Some("First")
    );

    // 4. Archive: None -> Some (Ok) -> None (Err) => must land on Some
    state.toggle_archive_session("s1");
    state.toggle_archive_session("s1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert!(
        state
            .overview
            .store
            .session("s1")
            .unwrap()
            .archived_at
            .is_some()
    );

    // 5. Move: w1 -> w2 (Ok) -> w1 (Err) => must land on w2
    state.move_session_to_workspace("s1", "w2");
    state.move_session_to_workspace("s1", "w1");
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);
    assert_eq!(
        state
            .overview
            .store
            .session("s1")
            .unwrap()
            .workspace_id
            .as_deref(),
        Some("w2")
    );
}
