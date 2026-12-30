use std::time::Duration;

use super::fixtures::*;
use mahcode_app::{
    model::{
        api::Client,
        servers::Server,
        sidebar::api::{Data, Want},
        socket::Incoming,
        source::Source,
        wire::{Event, ServerMessage},
    },
    ui::{
        Reply, Request,
        sidebar::{session_dialogs::BULK_DELETE_DIALOG_KEY, session_menu::MENU_KEY},
    },
};

#[test]
fn live_event_while_menu_or_dialog_open_closes_without_hitting_other_session() {
    let (mut state, _rx) = setup_state(
        vec![session("s1", "First", "w1"), session("s2", "Second", "w1")],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    state.open_rename_session_dialog("s1");
    assert!(state.sidebar.session_dialog.is_some());

    // Live refresh removes s1, leaves s2.
    state.apply_sidebar(
        &Want::Sessions,
        Ok(Data::Sessions(vec![session("s2", "Second", "w1")])),
    );
    assert!(state.sidebar.session_dialog.is_none());
    assert_eq!(
        state.overview.store.session("s2").unwrap().title.as_deref(),
        Some("Second")
    );
}

#[test]
fn server_switch_while_request_runs_ignores_late_reply() {
    let (mut state, rx) = setup_state(
        vec![session("s1", "Old", "w1")],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    state.rename_session("s1", "New");
    let req = rx.recv_timeout(Duration::from_secs(1)).expect("rename req");
    let seq = match req {
        Request::RenameSession { seq, .. } => seq,
        _ => panic!("expected RenameSession"),
    };

    // Switch server while request is in flight.
    state.servers.servers.push(Server {
        id: "srv2".into(),
        name: "Other".into(),
        base_url: "http://127.0.0.1:2".into(),
        ..Default::default()
    });
    let _ = state.switch_server("srv2");
    state.apply_sidebar(
        &Want::Sessions,
        Ok(Data::Sessions(vec![session("s1", "Fresh", "w1")])),
    );

    // Late error from old server must not roll back or toast on new server.
    state.apply(Reply::SessionRenamed {
        session_id: "s1".into(),
        seq,
        result: Err("old server error".into()),
    });
    assert_eq!(
        state.overview.store.session("s1").unwrap().title.as_deref(),
        Some("Fresh")
    );
    assert!(state.toast.is_none());
}

#[test]
fn harness_live_events_close_stale_overlays_and_reordered_rows_keep_target_id() {
    let (state, _rx) = setup_state(
        vec![
            session("s1", "Alpha", "w1"),
            session("s2", "Beta", "w1"),
            session("s3", "Gamma", "w1"),
        ],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    let mut rt = harness(state, WIDE);

    // 1. Open menu for s1, then reorder rows by pinning s3 -> menu still targets s1.
    right_click(&mut rt, "sess-s1");
    assert!(rt.presented(MENU_KEY).is_some());
    rt.update(|st, _| {
        st.overview
            .store
            .set_session_pinned_at("s3", Some("2026-12-30T12:00:00Z".into()));
    });
    settle(&mut rt);
    assert_eq!(
        rt.state
            .sidebar
            .session_menu
            .as_ref()
            .map(|m| m.session_id.as_str()),
        Some("s1")
    );

    // 2. Real SessionDeleted WS event for s1 closes the open menu without hitting s2/s3.
    rt.update(|st, _| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionDeleted {
                session_id: "s1".into(),
            },
        )]));
    });
    settle(&mut rt);
    assert!(rt.presented(MENU_KEY).is_none());

    // 3. Bulk delete dialog open for s2 + s3; SessionDeleted removes s2 from it, then s3 closes it.
    rt.update(|st, _| {
        st.sidebar.session_selection.selected.insert("s2".into());
        st.sidebar.session_selection.selected.insert("s3".into());
        st.open_bulk_delete_sessions_dialog();
    });
    settle(&mut rt);
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_some());

    rt.update(|st, _| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionDeleted {
                session_id: "s2".into(),
            },
        )]));
    });
    settle(&mut rt);
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_some());

    rt.update(|st, _| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionDeleted {
                session_id: "s3".into(),
            },
        )]));
    });
    settle(&mut rt);
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_none());
}

#[test]
fn sessions_list_arrival_during_pending_actions_keeps_optimistic_state() {
    let server = FixtureServer::start(vec![
        (200, serde_json::json!({"id":"s1","title":"Renamed","project_id":"p1","workspace_id":"w2","pinned_at":"2026-12-30T12:00:00Z","archived_at":"2026-12-30T12:01:00Z","status":"idle"}).to_string()),
        (200, serde_json::json!({"id":"s1","title":"Renamed","project_id":"p1","workspace_id":"w2","pinned_at":"2026-12-30T12:00:00Z","archived_at":"2026-12-30T12:01:00Z","status":"idle"}).to_string()),
        (200, "{}".into()),
        (200, serde_json::json!({"id":"s1","title":"Renamed","project_id":"p1","workspace_id":"w2","pinned_at":"2026-12-30T12:00:00Z","archived_at":"2026-12-30T12:01:00Z","status":"idle"}).to_string()),
        (200, serde_json::json!({"id":"s1","title":"Renamed","project_id":"p1","workspace_id":"w2","pinned_at":"2026-12-30T12:00:00Z","archived_at":"2026-12-30T12:01:00Z","status":"idle"}).to_string()),
        (200, "{}".into()),
    ]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![
            session("s1", "Original", "w1"),
            session("s2", "Other", "w1"),
        ],
        two_workspaces(),
        &server.base_url,
    );

    state.rename_session("s1", "Renamed");
    state.toggle_pin_session("s1");
    state.toggle_read_session("s1");
    state.toggle_archive_session("s1");
    state.move_session_to_workspace("s1", "w2");

    // Old list arrives while all 5 requests are still in flight.
    state.apply_overview(mahcode_app::model::overview::worker::Message::Fetched(
        mahcode_app::model::overview::api::Want::Sessions,
        Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
            session("s1", "Original", "w1"),
            session("s2", "Other", "w1"),
        ])),
    ));

    let s1 = state.overview.store.session("s1").unwrap();
    assert_eq!(s1.title.as_deref(), Some("Renamed"));
    assert!(s1.pinned_at.is_some());
    assert!(s1.unread);
    assert!(s1.archived_at.is_some());
    assert_eq!(s1.workspace_id.as_deref(), Some("w2"));

    for _ in 0..5 {
        run_one_request(&source, &rx, &mut state);
    }

    // Delete in flight + old list arrives + Ok reply arrives -> s1 must be gone.
    state.delete_session_now("s1");
    state.apply_overview(mahcode_app::model::overview::worker::Message::Fetched(
        mahcode_app::model::overview::api::Want::Sessions,
        Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
            session("s1", "Renamed", "w2"),
            session("s2", "Other", "w1"),
        ])),
    ));
    run_one_request(&source, &rx, &mut state);
    assert!(state.overview.store.session("s1").is_none());
}

#[test]
fn refused_rename_refreshes_the_title_from_another_client() {
    let server = FixtureServer::start(vec![(409, r#"{"error":"refused"}"#.into())]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (mut state, rx) = setup_state(
        vec![session("s1", "Original", "w1")],
        two_workspaces(),
        &server.base_url,
    );
    let (commands, requests) = std::sync::mpsc::channel();
    state.sidebar.connect(commands);

    state.rename_session("s1", "Optimistic");
    let other_client_list = vec![session("s1", "Other client's title", "w1")];
    state.apply_sidebar(
        &Want::Sessions,
        Ok(Data::Sessions(other_client_list.clone())),
    );
    let title = |state: &mahcode_app::ui::State| {
        state
            .overview
            .store
            .session("s1")
            .unwrap()
            .title
            .clone()
            .unwrap()
    };
    assert_eq!(title(&state), "Optimistic");

    run_one_request(&source, &rx, &mut state);
    assert_eq!(title(&state), "Original");
    assert!(
        matches!(
            requests.recv_timeout(std::time::Duration::from_secs(2)),
            Ok(mahcode_app::model::sidebar::worker::Command::Fetch(
                Want::Sessions
            ))
        ),
        "a refused rename should request a fresh list"
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(other_client_list)));
    assert_eq!(title(&state), "Other client's title");
}
