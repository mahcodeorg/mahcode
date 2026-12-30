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
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::sidebar::session_dialogs::{
    BULK_DELETE_DIALOG_KEY, DELETE_DIALOG_KEY, MOVE_DIALOG_KEY, RENAME_DIALOG_KEY,
};
use mahcode_app::ui::sidebar::session_menu::MENU_KEY;
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{
    App, AppSpec, Env, Key, KeyEvent, Modifier, Mods, PhysicalInput, PhysicalKeyCode, Runtime,
    TouchPhase,
};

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

fn pump_requests(rt: &mut Runtime<State>, rx: &mpsc::Receiver<Request>, source: &Source) {
    while let Ok(req) = rx.try_recv() {
        if let Some(reply) = loader::fetch(source, req) {
            rt.update(|st, _| st.apply(reply));
        }
    }
    settle(rt);
}

#[test]
fn harness_clicks_every_menu_entry_and_dialog_and_records_requests() {
    let s1_renamed = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w1",
        "status": "idle"
    })
    .to_string();
    let s1_moved = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "status": "idle"
    })
    .to_string();
    let s1_pinned = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "pinned_at": "2026-12-30T12:00:00Z",
        "status": "idle"
    })
    .to_string();
    let s1_archived = serde_json::json!({
        "id": "s1",
        "title": "Alpha Renamed",
        "project_id": "p1",
        "workspace_id": "w2",
        "pinned_at": "2026-12-30T12:00:00Z",
        "archived_at": "2026-12-30T12:05:00Z",
        "status": "idle"
    })
    .to_string();
    let s_fork = serde_json::json!({
        "id": "s-fork",
        "title": "Alpha Renamed (fork)",
        "project_id": "p1",
        "workspace_id": "w2",
        "status": "idle"
    })
    .to_string();

    let server = FixtureServer::start(vec![
        (200, s1_renamed),
        (200, s1_moved),
        (200, s1_pinned),
        (200, "{}".into()),
        (200, s_fork),
        (200, s1_archived),
        (200, "{}".into()),
    ]);
    let source = Source::Daemon(Client::new(&server.base_url));
    let (state, rx) = setup_state(
        vec![session("s1", "Alpha", "w1"), session("s2", "Beta", "w1")],
        two_workspaces(),
        &server.base_url,
    );
    let mut rt = harness(state, WIDE);

    // 1. Rename via dialog Save button
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-rename");
    assert!(rt.presented(RENAME_DIALOG_KEY).is_some());
    assert_eq!(rt.presented_focus_key(), Some("rename-session-input"));
    rt.update(|st, _| {
        if let Some(mahcode_app::ui::sidebar::session_dialogs::SessionDialog::Rename {
            title,
            ..
        }) = &mut st.sidebar.session_dialog
        {
            **title = rune::TextEdit::new("Alpha Renamed");
        }
    });
    settle(&mut rt);
    click(&mut rt, "rename-session-save");
    pump_requests(&mut rt, &rx, &source);

    // 2. Move to workspace via dialog row click
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-move");
    assert!(rt.presented(MOVE_DIALOG_KEY).is_some());
    click(&mut rt, "move-ws-w2");
    pump_requests(&mut rt, &rx, &source);

    // 3. Pin
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-pin");
    pump_requests(&mut rt, &rx, &source);

    // 4. Mark as unread
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-read");
    pump_requests(&mut rt, &rx, &source);

    // 5. Fork
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-fork");
    pump_requests(&mut rt, &rx, &source);
    assert!(rt.state.overview.store.session("s-fork").is_some());

    // 6. Archive (s2, since s1 is under w2 worktree now)
    right_click(&mut rt, "sess-s2");
    click(&mut rt, "sess-menu-item-archive");
    pump_requests(&mut rt, &rx, &source);

    // 7. Delete s-fork via confirmation dialog
    right_click(&mut rt, "sess-s-fork");
    click(&mut rt, "sess-menu-item-delete");
    assert!(rt.presented(DELETE_DIALOG_KEY).is_some());
    click(&mut rt, "delete-session-confirm");
    pump_requests(&mut rt, &rx, &source);
    assert!(rt.state.overview.store.session("s-fork").is_none());

    let reqs = server.take_requests();
    let summary: Vec<(&str, &str)> = reqs
        .iter()
        .map(|r| (r.method.as_str(), r.path.as_str()))
        .collect();
    assert!(summary.contains(&("PATCH", "/api/sessions/s1")));
    assert!(summary.contains(&("DELETE", "/api/sessions/s1/read")));
    assert!(summary.contains(&("POST", "/api/sessions/s1/fork")));
    assert!(summary.contains(&("PATCH", "/api/sessions/s2")));
    assert!(summary.contains(&("DELETE", "/api/sessions/s-fork")));
}

#[test]
fn harness_cmd_and_shift_clicks_and_bulk_delete_cancel_clears_selection() {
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

    // Real Cmd+click on s1, then Shift+click on s3.
    rt.set_modifier_keys(true);
    let cmd_mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::SuperLeft,
            mods: cmd_mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::SuperLeft),
    );
    rt.click("sess-s1");
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::SuperLeft,
            mods: Mods::default(),
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::SuperLeft),
    );
    settle(&mut rt);

    let shift_mods = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::ShiftLeft,
            mods: shift_mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::ShiftLeft),
    );
    rt.click("sess-s3");
    rt.physical_key_input_with_modifier(
        PhysicalInput::Key {
            key: PhysicalKeyCode::ShiftLeft,
            mods: Mods::default(),
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        None,
        None,
        Some(Modifier::ShiftLeft),
    );
    settle(&mut rt);

    assert_eq!(rt.state.sidebar.session_selection.selected.len(), 3);
    assert!(rt.presented("session-selection-toolbar").is_some());

    // Open bulk delete dialog and Cancel -> clears selection (web parity).
    click(&mut rt, "bulk-delete-toolbar-btn");
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_some());
    click(&mut rt, "bulk-delete-cancel");
    assert!(rt.presented(BULK_DELETE_DIALOG_KEY).is_none());
    assert!(rt.state.sidebar.session_selection.selected.is_empty());
}

#[test]
fn harness_keyboard_escape_restores_focus_and_enter_does_not_delete() {
    let (state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        two_workspaces(),
        "http://127.0.0.1:1",
    );
    let mut rt = harness(state, WIDE);

    right_click(&mut rt, "sess-s1");
    assert!(rt.presented(MENU_KEY).is_some());
    rt.key(key_ev(Key::Down));
    settle(&mut rt);
    rt.key(key_ev(Key::Escape));
    settle(&mut rt);
    assert!(rt.presented(MENU_KEY).is_none());
    assert_eq!(rt.presented_focus_key(), Some("sess-s1"));

    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-delete");
    assert!(rt.presented(DELETE_DIALOG_KEY).is_some());
    assert_ne!(rt.presented_focus_key(), Some("delete-session-confirm"));
    rt.key(key_ev(Key::Enter));
    settle(&mut rt);
    assert!(rt.state.overview.store.session("s1").is_some());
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
fn phone_390_long_press_opens_menu_without_opening_session_or_drag() {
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

#[test]
fn copy_resume_command_includes_address_for_named_server() {
    let (mut state, _rx) = setup_state(
        vec![session("s1", "Alpha", "w1")],
        two_workspaces(),
        "My Named Server",
    );
    state.servers.servers.push(Server {
        id: "srv1".into(),
        name: "My Named Server".into(),
        base_url: "http://10.0.0.5:4040".into(),
        ..Default::default()
    });
    state.active_server_id = Some("srv1".into());

    let mem = rune::clipboard::memory();
    let mut rt = harness(state, WIDE);
    rt.use_clipboard(&mem);
    right_click(&mut rt, "sess-s1");
    click(&mut rt, "sess-menu-item-copy-resume");
    assert_eq!(
        mem.text().as_deref().map(String::as_str),
        Some("mahcode tui --session s1 --address http://10.0.0.5:4040")
    );
}
