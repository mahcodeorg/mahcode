//! Integration tests for PARITY item 3: session context menu, multi-selection, dialogs,
//! optimistic rollback, bulk delete, live events, server switch, and 390 px touch long-press.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::layout::{WorkspaceLayout, create_default_session_layout};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::servers::Server;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::selection::ClickModifiers;
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::ui::sidebar::session_dialogs::{
    BULK_DELETE_DIALOG_KEY, DELETE_DIALOG_KEY, MOVE_DIALOG_KEY, RENAME_DIALOG_KEY,
};
use mahcode_app::ui::sidebar::session_menu::MENU_KEY;
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase};

const WIDE: (f32, f32) = (1200.0, 820.0);
const PHONE: (f32, f32) = (390.0, 844.0);

#[derive(Clone, Debug)]
struct RecordedReq {
    method: String,
    path: String,
    body: String,
}

struct FixtureServer {
    base_url: String,
    requests: Arc<Mutex<Vec<RecordedReq>>>,
    shutdown: Arc<Mutex<bool>>,
}

impl FixtureServer {
    fn start(responses: Vec<(u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking listener");
        let addr = listener.local_addr().expect("local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let responses = Arc::new(Mutex::new(VecDeque::from(responses)));
        let shutdown = Arc::new(Mutex::new(false));

        let reqs_bg = Arc::clone(&requests);
        let resps_bg = Arc::clone(&responses);
        let stop_bg = Arc::clone(&shutdown);

        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                if *stop_bg.lock().unwrap() {
                    break;
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        if let Some(req) = read_http_request(&mut stream) {
                            reqs_bg.lock().unwrap().push(req);
                            let (status, body) = resps_bg
                                .lock()
                                .unwrap()
                                .pop_front()
                                .unwrap_or((200, "{}".to_owned()));
                            let reason = if status < 300 { "OK" } else { "Error" };
                            let reply = format!(
                                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(reply.as_bytes());
                            let _ = stream.flush();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            requests,
            shutdown,
        }
    }

    fn take_requests(&self) -> Vec<RecordedReq> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        *self.shutdown.lock().unwrap() = true;
    }
}

fn read_http_request(stream: &mut std::net::TcpStream) -> Option<RecordedReq> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let content_len: usize = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);

    let body_start = header_end + 4;
    while buf.len() < body_start + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[body_start..buf.len().min(body_start + content_len)])
        .to_string();
    Some(RecordedReq { method, path, body })
}

fn session(id: &str, title: &str, ws_id: &str) -> Session {
    Session {
        id: id.to_owned(),
        title: Some(title.to_owned()),
        status: "idle".to_owned(),
        project_id: "p1".to_owned(),
        workspace_id: Some(ws_id.to_owned()),
        created_at: "2026-12-01T00:00:00Z".to_owned(),
        updated_at: "2026-12-30T10:00:00Z".to_owned(),
        ..Default::default()
    }
}

fn setup_state(
    sessions: Vec<Session>,
    workspaces: Vec<Workspace>,
    base_url: &str,
) -> (State, mpsc::Receiver<Request>) {
    let (tx, rx) = mpsc::channel();
    let mut state = State::new(base_url.to_owned(), tx);
    state.bots_loaded = true;
    state.sidebar.store.projects_loaded = true;
    state.apply_sidebar(
        &Want::Projects,
        Ok(Data::Projects(vec![Project {
            id: "p1".to_owned(),
            name: "greenhouse".to_owned(),
            path: "/work/greenhouse".to_owned(),
            ..Default::default()
        }])),
    );
    state.apply_sidebar(
        &Want::Workspaces("p1".to_owned()),
        Ok(Data::Workspaces(workspaces)),
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
    state.sidebar.store.ui_state_loaded = true;
    (state, rx)
}

fn two_workspaces() -> Vec<Workspace> {
    vec![
        Workspace {
            id: "w1".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Primary,
            name: "greenhouse".to_owned(),
            ..Default::default()
        },
        Workspace {
            id: "w2".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Managed,
            name: "feat-branch".to_owned(),
            ..Default::default()
        },
    ]
}

fn run_one_request(source: &Source, rx: &mpsc::Receiver<Request>, state: &mut State) {
    let req = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("expected request");
    let reply = loader::fetch(source, req).expect("loader reply");
    state.apply(reply);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn harness(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut spec = AppSpec::without_init("test", size, ui::view);
    spec.poll = Some(ui::poll);
    let env = Env::new(true, 1.0);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, env);
    settle(&mut rt);
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    let (x, y) = (rect[0] + 40.0, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

fn key_ev(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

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
fn ui_menu_dialogs_keyboard_selection_and_390_long_press() {
    // 1. Wide desktop: right-click, keyboard Escape + focus return, Shift/Cmd selection, delete dialog.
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
    assert!(rt.presented("sess-s1").is_some());

    // Right-click opens menu; Move to workspace is present (>1 workspace).
    right_click(&mut rt, "sess-s1");
    assert!(rt.presented(MENU_KEY).is_some());
    assert!(rt.presented("sess-menu-item-move").is_some());
    assert!(rt.presented("sess-menu-item-rename").is_some());

    // Arrow down moves focus; Escape closes and returns focus to row.
    rt.key(key_ev(Key::Down));
    settle(&mut rt);
    rt.key(key_ev(Key::Escape));
    settle(&mut rt);
    assert!(rt.presented(MENU_KEY).is_none());

    // Open Delete dialog -> asks first; Enter does NOT confirm delete.
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-delete");
    assert!(rt.presented(DELETE_DIALOG_KEY).is_some());
    assert_ne!(rt.presented_focus_key(), Some("delete-session-confirm"));
    rt.key(key_ev(Key::Enter));
    settle(&mut rt);
    assert!(rt.state.overview.store.session("s1").is_some());
    if rt.presented(DELETE_DIALOG_KEY).is_some() {
        click(&mut rt, "delete-session-cancel");
    }
    assert!(rt.presented(DELETE_DIALOG_KEY).is_none());

    // Open Rename & Move dialogs.
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-rename");
    assert!(rt.presented(RENAME_DIALOG_KEY).is_some());
    click(&mut rt, "rename-session-cancel");

    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-move");
    assert!(rt.presented(MOVE_DIALOG_KEY).is_some());
    click(&mut rt, "move-session-dialog-close");

    // Selection: Cmd+click s1, Shift+click s3 -> 3 selected -> Bulk delete dialog.
    let ordered = vec!["s1".into(), "s2".into(), "s3".into()];
    rt.update(|st, _| {
        st.click_session_row(
            "s1",
            &ordered,
            ClickModifiers {
                meta: true,
                ..Default::default()
            },
        );
        st.click_session_row(
            "s3",
            &ordered,
            ClickModifiers {
                shift: true,
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert!(rt.presented("session-selection-toolbar").is_some());
    click(&mut rt, "bulk-delete-toolbar-btn");
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_some());
    click(&mut rt, "bulk-delete-cancel");

    // 2. Phone (390 px, touch): long-press opens session menu without opening session or dragging.
    let (phone_state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        vec![two_workspaces().remove(0)],
        "http://127.0.0.1:1",
    );
    let mut prt = harness(phone_state, PHONE);
    prt.update(|st, tx| st.open_drawer(tx));
    settle(&mut prt);
    let (rect, _) = prt.presented("sess-wrap-s1").expect("sess-wrap-s1");
    let (x, y) = (rect[0] + 40.0, rect[1] + rect[3] * 0.5);
    prt.touch(0, TouchPhase::Started, x, y, 0.0);
    for _ in 0..45 {
        prt.frame(1.0 / 60.0);
    }
    prt.touch(0, TouchPhase::Ended, x, y, 0.75);
    settle(&mut prt);
    assert!(prt.presented(MENU_KEY).is_some());
    assert!(prt.presented("sess-menu-item-move").is_none());
    assert_eq!(prt.state.managed_session_id(), None);
}
