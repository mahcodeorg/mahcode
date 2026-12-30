use super::fixtures::*;
use mahcode_app::model::{
    api::Client,
    layout::{WorkspaceLayout, create_default_session_layout},
    source::Source,
};

#[test]
fn every_menu_entry_sends_exact_request_and_updates_state() {
    let s1_renamed = serde_json::json!({
        "id": "s1",
        "title": "Renamed",
        "project_id": "p1",
        "workspace_id": "w1",
        "status": "idle"
    })
    .to_string();
    let s1_pinned = serde_json::json!({
        "id": "s1",
        "title": "Renamed",
        "project_id": "p1",
        "workspace_id": "w1",
        "pinned_at": "2026-12-30T12:00:00Z",
        "status": "idle"
    })
    .to_string();
    let s1_moved = serde_json::json!({
        "id": "s1",
        "title": "Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "pinned_at": "2026-12-30T12:00:00Z",
        "status": "idle"
    })
    .to_string();
    let s1_archived = serde_json::json!({
        "id": "s1",
        "title": "Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "pinned_at": "2026-12-30T12:00:00Z",
        "archived_at": "2026-12-30T12:05:00Z",
        "status": "idle"
    })
    .to_string();
    let s_forked = serde_json::json!({
        "id": "s-fork",
        "title": "Renamed (fork)",
        "project_id": "p1",
        "workspace_id": "w2",
        "status": "idle"
    })
    .to_string();

    let server = FixtureServer::start(vec![
        (200, s1_renamed),
        (200, s1_pinned),
        (200, "{}".into()),
        (200, "{}".into()),
        (200, s1_moved),
        (200, s1_archived),
        (200, s_forked),
        (200, "{}".into()),
    ]);
    let client = Client::new(&server.base_url);
    let source = Source::Daemon(client);

    let (mut state, rx) = setup_state(
        vec![session("s1", "First", "w1"), session("s2", "Second", "w1")],
        two_workspaces(),
        &server.base_url,
    );

    // 1. Rename
    state.rename_session("s1", "  Renamed  ");
    run_one_request(&source, &rx, &mut state);
    assert_eq!(
        state.overview.store.session("s1").unwrap().title.as_deref(),
        Some("Renamed")
    );

    // 2. Pin
    state.toggle_pin_session("s1");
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

    // 3. Mark unread -> Mark read
    state.toggle_read_session("s1");
    run_one_request(&source, &rx, &mut state);
    assert!(state.overview.store.session("s1").unwrap().unread);
    state.toggle_read_session("s1");
    run_one_request(&source, &rx, &mut state);
    assert!(!state.overview.store.session("s1").unwrap().unread);

    // 4. Move to workspace
    state.move_session_to_workspace("s1", "w2");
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

    // 5. Archive
    state.toggle_archive_session("s1");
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

    // 6. Fork
    state.fork_session("s1");
    run_one_request(&source, &rx, &mut state);
    assert!(state.overview.store.session("s-fork").is_some());
    assert_eq!(
        state.toast.as_ref().map(|t| t.message.as_str()),
        Some("Session forked")
    );

    let reqs = server.take_requests();
    assert_eq!(reqs.len(), 7);
    assert_eq!(
        (reqs[0].method.as_str(), reqs[0].path.as_str()),
        ("PATCH", "/api/sessions/s1")
    );
    assert!(reqs[0].body.contains("\"title\":\"Renamed\""));
    assert_eq!(
        (reqs[1].method.as_str(), reqs[1].path.as_str()),
        ("PATCH", "/api/sessions/s1")
    );
    assert!(reqs[1].body.contains("\"pinned\":true"));
    assert_eq!(
        (reqs[2].method.as_str(), reqs[2].path.as_str()),
        ("DELETE", "/api/sessions/s1/read")
    );
    assert_eq!(
        (reqs[3].method.as_str(), reqs[3].path.as_str()),
        ("POST", "/api/sessions/s1/read")
    );
    assert_eq!(
        (reqs[4].method.as_str(), reqs[4].path.as_str()),
        ("PATCH", "/api/sessions/s1")
    );
    assert!(reqs[4].body.contains("\"workspace_id\":\"w2\""));
    assert_eq!(
        (reqs[5].method.as_str(), reqs[5].path.as_str()),
        ("PATCH", "/api/sessions/s1")
    );
    assert!(reqs[5].body.contains("\"archived\":true"));
    assert_eq!(
        (reqs[6].method.as_str(), reqs[6].path.as_str()),
        ("POST", "/api/sessions/s1/fork")
    );

    // Drain background chat-open requests triggered by opening the forked session.
    while rx.try_recv().is_ok() {}

    // 7. Delete
    state.delete_session_now("s1");
    run_one_request(&source, &rx, &mut state);
    assert!(state.overview.store.session("s1").is_none());

    let del_reqs = server.take_requests();
    assert_eq!(del_reqs.len(), 1);
    assert_eq!(
        (del_reqs[0].method.as_str(), del_reqs[0].path.as_str()),
        ("DELETE", "/api/sessions/s1")
    );
}

#[test]
fn bulk_delete_with_one_failure_keeps_failed_and_reports_count() {
    let err = r#"{"error":"locked","message":"running"}"#.to_owned();
    let server = FixtureServer::start(vec![(200, "{}".into()), (409, err)]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![session("s1", "One", "w1"), session("s2", "Two", "w1")],
        two_workspaces(),
        &server.base_url,
    );

    state.bulk_delete_sessions(&["s1".to_owned(), "s2".to_owned()]);
    run_one_request(&source, &rx, &mut state);
    run_one_request(&source, &rx, &mut state);

    assert!(state.overview.store.session("s1").is_none());
    assert!(state.overview.store.session("s2").is_some());
    let toast = state.toast.as_ref().expect("bulk error toast");
    assert!(toast.message.contains("Could not delete 1 of 2 sessions"));
}

#[test]
fn delete_open_session_closes_its_tab_and_clears_focus() {
    let server = FixtureServer::start(vec![(200, "{}".into())]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![session("s1", "Open", "w1"), session("s2", "Other", "w1")],
        two_workspaces(),
        &server.base_url,
    );
    let layout: WorkspaceLayout = create_default_session_layout("s1", "tab-s1", "group-1", 1);
    state.layout = Some(layout);
    assert_eq!(state.managed_session_id(), Some("s1"));

    state.delete_session_now("s1");
    run_one_request(&source, &rx, &mut state);

    assert!(state.overview.store.session("s1").is_none());
    assert_ne!(state.managed_session_id(), Some("s1"));
}
