//! Integration tests for L2 left menu resize, tab order, drawer resize, and pin rollback.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::servers::Server;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::store::Saved;
use mahcode_app::model::types::Bot;
use mahcode_app::ui::sidebar::options::ANCHOR_KEY as OPTIONS_BTN_KEY;
use mahcode_app::ui::sidebar::resizer::{
    HANDLE_KEY, SIDEBAR_DEFAULT, SIDEBAR_MAX, SIDEBAR_MIN, clamp_sidebar_width,
};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

fn key_ev(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

fn fixture_state(
    projects: Vec<Project>,
    workspaces: Vec<Workspace>,
    bots: Vec<Bot>,
    sessions: Vec<Session>,
) -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("local".into(), tx);
    state.bots = bots;
    state.bots_loaded = true;
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(projects.clone())));
    for p in &projects {
        let ws: Vec<Workspace> = workspaces
            .iter()
            .filter(|w| w.project_id == p.id)
            .cloned()
            .collect();
        state.apply_sidebar(&Want::Workspaces(p.id.clone()), Ok(Data::Workspaces(ws)));
    }
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
    state.sidebar.store.ui_state_loaded = true;
    state
}

fn sample_project() -> Project {
    Project {
        id: "p1".into(),
        name: "greenhouse".into(),
        path: "/work/greenhouse".into(),
        sort_order: Some(0),
        ..Default::default()
    }
}

fn sample_workspace() -> Workspace {
    Workspace {
        id: "w1".into(),
        project_id: "p1".into(),
        kind: WorkspaceKind::Primary,
        name: "greenhouse".into(),
        created_at: "2026-12-01T00:00:00Z".into(),
        last_activity_at: "2026-12-30T00:00:00Z".into(),
        ..Default::default()
    }
}

fn sample_bot() -> Bot {
    let mut bot = Bot {
        id: "b1".into(),
        session_id: "bs1".into(),
        name: "Gardener".into(),
        description: "Looks after plants".into(),
        icon: "avatar:201".into(),
        status: "idle".into(),
        kind: "project".into(),
        ..Default::default()
    };
    bot.details.project_id = "p1".into();
    bot.selected_model = Some("claude-code/sonnet".into());
    bot
}

#[test]
fn sidebar_width_clamp_drag_double_press_clamp_and_persistence() {
    assert_eq!(clamp_sidebar_width(100.0, 1440.0), SIDEBAR_MIN);
    assert_eq!(clamp_sidebar_width(900.0, 1440.0), SIDEBAR_MAX);
    assert_eq!(clamp_sidebar_width(500.0, 920.0), 440.0);
    assert_eq!(clamp_sidebar_width(f32::NAN, 1440.0), SIDEBAR_DEFAULT);

    let state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar_width(1440.0), SIDEBAR_DEFAULT);

    let (hx, hy) = rt.find(HANDLE_KEY).expect("resizer handle");
    rt.pointer_move(hx, hy);
    rt.frame(1.0 / 60.0);
    if let Some(hints) = rt.damage_hints() {
        assert!(
            hints.full_reason.is_none(),
            "resizer hover caused full-window damage: {:?}",
            hints.full_reason
        );
    }

    rt.pointer_down(hx, hy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(hx + 100.0, hy);
    rt.frame(1.0 / 60.0);
    assert!(
        (rect_of(&rt, "sidebar-column")[2] - (SIDEBAR_DEFAULT + 100.0)).abs() < 1.0,
        "drag preview width={}",
        rect_of(&rt, "sidebar-column")[2]
    );
    rt.pointer_up(hx + 100.0, hy);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.app_prefs.sidebar_width, Some(436));

    let (hx2, hy2) = rt.find(HANDLE_KEY).expect("resizer handle after drag");
    rt.pointer_down(hx2, hy2);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(hx2 + 40.0, hy2);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(hx2, hy2);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(hx2, hy2);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.app_prefs.sidebar_width, Some(436));

    rt.set_viewport((900.0, 900.0), 1.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        (rect_of(&rt, "sidebar-column")[2] - 420.0).abs() < 0.5,
        "clamped={}",
        rect_of(&rt, "sidebar-column")[2]
    );
    assert_eq!(rt.state.app_prefs.sidebar_width, Some(436));

    rt.set_viewport((1440.0, 900.0), 1.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        (rect_of(&rt, "sidebar-column")[2] - 436.0).abs() < 0.5,
        "restored={}",
        rect_of(&rt, "sidebar-column")[2]
    );

    let (hx3, hy3) = rt.find(HANDLE_KEY).expect("resizer handle");
    rt.pointer_move(hx3, hy3);
    rt.pointer_down(hx3, hy3);
    rt.pointer_up(hx3, hy3);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(hx3, hy3);
    rt.pointer_up(hx3, hy3);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar_width(1440.0), SIDEBAR_DEFAULT);
    assert_eq!(rt.state.app_prefs.sidebar_width, None);

    rt.click(HANDLE_KEY);
    rt.frame(1.0 / 60.0);
    rt.key(key_ev(Key::Right));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar_width(1440.0), SIDEBAR_DEFAULT + 16.0);
    assert_eq!(rt.state.app_prefs.sidebar_width, Some(352));

    let saved_json = serde_json::to_string(&Saved {
        prefs: rt.state.app_prefs.clone(),
        ..Saved::default()
    })
    .unwrap();
    let decoded: Saved = serde_json::from_str(&saved_json).unwrap();
    assert_eq!(decoded.prefs.sidebar_width, Some(352));

    rt.key(key_ev(Key::Home));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar_width(1440.0), SIDEBAR_DEFAULT);
    assert_eq!(rt.state.app_prefs.sidebar_width, None);
}

#[test]
fn server_switch_resets_options_open_and_resize_drag() {
    let mut state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    state.servers.servers.push(Server {
        id: "srv2".into(),
        name: "Remote".into(),
        base_url: "http://127.0.0.1:4141".into(),
        ..Default::default()
    });
    state.sidebar.options_open = true;
    state.set_sidebar_width(Some(420.0), false, 1440.0);
    assert!(state.sidebar.resize_drag.is_some());

    let _ = state.switch_server("srv2");
    assert!(!state.sidebar.options_open);
    assert!(state.sidebar.resize_drag.is_none());
}

#[test]
fn pin_session_plumbing_http_matching_rollback_and_late_reply_guard() {
    let s1 = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Watering plan".into()),
        status: "idle".into(),
        pinned_at: None,
        created_at: "2026-12-30T00:00:00Z".into(),
        updated_at: "2026-12-30T01:00:00Z".into(),
        ..Default::default()
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let (req_tx, req_rx) = mpsc::channel::<(String, String)>();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // macOS hands the listener's non-blocking mode on to the accepted stream.
                    let _ = stream.set_nonblocking(false);
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = raw.lines().next().unwrap_or("").to_string();
                    let body = raw.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                    let _ = req_tx.send((first_line, body));
                    let resp_body = r#"{"id":"s1","project_id":"p1","title":"Watering plan","status":"idle","pinned_at":"2026-12-30T05:00:00Z","created_at":"2026-12-30T00:00:00Z","updated_at":"2026-12-30T01:00:00Z"}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    break;
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let (tx, rx) = mpsc::channel();
    let mut state = State::new("local".into(), tx);
    state.bots = vec![sample_bot()];
    state.bots_loaded = true;
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(vec![sample_project()])));
    state.apply_sidebar(
        &Want::Workspaces("p1".into()),
        Ok(Data::Workspaces(vec![sample_workspace()])),
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(vec![s1])));

    state.toggle_pin_session("s1");
    let req = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("PinSession request");
    let source = Source::Daemon(mahcode_app::model::api::Client::new(&format!(
        "http://{addr}"
    )));
    let reply = mahcode_app::loader::fetch(&source, req).expect("loader reply");
    let (line, body) = req_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("HTTP request");
    assert!(line.starts_with("PATCH /api/sessions/s1 "), "{line}");
    assert!(body.contains("\"pinned\":true"), "{body}");
    state.apply(reply);
    assert_eq!(
        state
            .overview
            .store
            .sessions()
            .data
            .unwrap()
            .iter()
            .find(|s| s.id == "s1")
            .unwrap()
            .pinned_at
            .as_deref(),
        Some("2026-12-30T05:00:00Z")
    );

    state.toggle_pin_session("s1");
    let req2 = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("PinSession unpin");
    let seq2 = match req2 {
        mahcode_app::ui::Request::PinSession { seq, .. } => seq,
        other => panic!("unexpected request: {other:?}"),
    };
    state.apply(Reply::SessionPinned {
        session_id: "s1".into(),
        seq: seq2,
        result: Err("server refused".into()),
    });
    assert_eq!(
        state
            .overview
            .store
            .sessions()
            .data
            .unwrap()
            .iter()
            .find(|s| s.id == "s1")
            .unwrap()
            .pinned_at
            .as_deref(),
        Some("2026-12-30T05:00:00Z")
    );
    assert_eq!(
        state.toast.as_ref().map(|t| t.message.as_str()),
        Some("server refused")
    );

    state.toggle_pin_session("s1");
    let req_stale = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let seq_stale = match req_stale {
        mahcode_app::ui::Request::PinSession { seq, .. } => seq,
        _ => unreachable!(),
    };
    state.toggle_pin_session("s1");
    let _ = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    state.apply(Reply::SessionPinned {
        session_id: "s1".into(),
        seq: seq_stale,
        result: Err("stale error".into()),
    });
    assert!(
        state
            .overview
            .store
            .sessions()
            .data
            .unwrap()
            .iter()
            .find(|s| s.id == "s1")
            .unwrap()
            .pinned_at
            .is_some()
    );
}

#[test]
fn wide_window_tab_order_follows_rail_menu_header_chat() {
    let mut state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    state.select("b1");

    let mut spec = AppSpec::without_init("tab_order", (1440.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    let mut order: Vec<String> = Vec::new();
    for _ in 0..32 {
        rt.key(key_ev(Key::Tab));
        rt.frame(1.0 / 60.0);
        if let Some(k) = rt.focused_key() {
            let k = k.to_owned();
            if order.last().map(String::as_str) != Some(k.as_str()) {
                order.push(k);
            }
        }
    }

    let pos = |prefix: &str| {
        order
            .iter()
            .position(|k| k.starts_with(prefix))
            .unwrap_or_else(|| panic!("missing focus stop starting with {prefix:?} in {order:?}"))
    };

    let i_rail = pos("rail-automations");
    let i_rail_settings = pos("rail-settings");
    let i_sidebar = pos("sidebar-tab-projects");
    let i_options = pos(OPTIONS_BTN_KEY);
    let i_resizer = pos(HANDLE_KEY);
    let i_header = pos("show-sidebar");
    let i_draft = pos("draft");

    assert!(i_rail < i_rail_settings, "order={order:?}");
    assert!(i_rail_settings < i_sidebar, "order={order:?}");
    assert!(i_sidebar < i_options, "order={order:?}");
    assert!(i_options < i_resizer, "order={order:?}");
    assert!(i_resizer < i_header, "order={order:?}");
    assert!(i_header < i_draft, "order={order:?}");
}

#[test]
fn drawer_resize_narrow_to_wide_to_narrow_and_width_follows_92_percent_max_480() {
    let mut state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    state.select("b1");

    let mut spec = AppSpec::without_init("drawer_resize", (390.0, 844.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((390.0, 844.0), Env::new(true, 1.0));
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }

    rt.click("menu");
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.drawer.is_open());
    let w390 = rect_of(&rt, "drawer-panel")[2];
    assert!((w390 - 390.0 * 0.92).abs() < 0.5, "w390={w390}");

    rt.set_viewport((600.0, 844.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.drawer.is_open());
    let w600 = rect_of(&rt, "drawer-panel")[2];
    assert!((w600 - 480.0).abs() < 0.5, "w600={w600}");

    rt.set_viewport((400.0, 844.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    let w400 = rect_of(&rt, "drawer-panel")[2];
    assert!((w400 - 400.0 * 0.92).abs() < 0.5, "w400={w400}");

    rt.set_viewport((1200.0, 900.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.find("drawer").is_none());
    assert!(rt.find("rail").is_some());
    assert!(rt.find("sidebar-column").is_some());
    assert!(!rt.state.drawer.is_open());

    rt.set_viewport((390.0, 844.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.drawer.is_open());
    assert!(rt.find("drawer").is_none());
}

#[test]
fn two_quick_failing_pin_toggles_roll_back_to_confirmed_value() {
    let (req_tx, req_rx) = mpsc::channel();
    let mut state = State::new("local".into(), req_tx);
    state.bots = vec![sample_bot()];
    state.bots_loaded = true;
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(vec![sample_project()])));
    state.apply_sidebar(
        &Want::Workspaces("p1".into()),
        Ok(Data::Workspaces(vec![sample_workspace()])),
    );
    let ses = Session {
        id: "ses-pin".to_owned(),
        workspace_id: Some("w1".to_owned()),
        status: "idle".to_owned(),
        ..Default::default()
    };
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(vec![ses])));

    state.toggle_pin_session("ses-pin");
    state.toggle_pin_session("ses-pin");

    let reqs: Vec<_> = req_rx.try_iter().collect();
    assert_eq!(reqs.len(), 2);
    let seq1 = match &reqs[0] {
        mahcode_app::ui::Request::PinSession { seq, pinned, .. } => {
            assert!(*pinned);
            *seq
        }
        other => panic!("unexpected request: {other:?}"),
    };
    let seq2 = match &reqs[1] {
        mahcode_app::ui::Request::PinSession { seq, pinned, .. } => {
            assert!(!*pinned);
            *seq
        }
        other => panic!("unexpected request: {other:?}"),
    };

    state.apply(Reply::SessionPinned {
        session_id: "ses-pin".to_owned(),
        seq: seq1,
        result: Err("first failed".to_owned()),
    });
    state.apply(Reply::SessionPinned {
        session_id: "ses-pin".to_owned(),
        seq: seq2,
        result: Err("second failed".to_owned()),
    });
    assert!(
        state
            .overview
            .store
            .session("ses-pin")
            .expect("session")
            .pinned_at
            .is_none(),
        "must roll back to last confirmed value (unpinned)"
    );

    state.toggle_pin_session("ses-pin");
    state.toggle_pin_session("ses-pin");
    let reqs_b: Vec<_> = req_rx.try_iter().collect();
    let seq_b1 = match &reqs_b[0] {
        mahcode_app::ui::Request::PinSession { seq, .. } => *seq,
        other => panic!("unexpected request: {other:?}"),
    };
    let seq_b2 = match &reqs_b[1] {
        mahcode_app::ui::Request::PinSession { seq, .. } => *seq,
        other => panic!("unexpected request: {other:?}"),
    };
    let updated_b1 = Session {
        id: "ses-pin".to_owned(),
        pinned_at: Some("2026-12-30T09:00:00Z".to_owned()),
        ..Default::default()
    };
    state.apply(Reply::SessionPinned {
        session_id: "ses-pin".to_owned(),
        seq: seq_b1,
        result: Ok(Box::new(updated_b1)),
    });
    state.apply(Reply::SessionPinned {
        session_id: "ses-pin".to_owned(),
        seq: seq_b2,
        result: Err("second failed".to_owned()),
    });
    assert_eq!(
        state
            .overview
            .store
            .session("ses-pin")
            .expect("session")
            .pinned_at
            .as_deref(),
        Some("2026-12-30T09:00:00Z"),
        "stale seq1 success must update confirmed value before seq2 fails"
    );

    state.toggle_pin_session("ses-pin");
    state.toggle_pin_session("ses-pin");
    let reqs_c: Vec<_> = req_rx.try_iter().collect();
    let seq_c1 = match &reqs_c[0] {
        mahcode_app::ui::Request::PinSession { seq, .. } => *seq,
        other => panic!("unexpected request: {other:?}"),
    };
    let seq_c2 = match &reqs_c[1] {
        mahcode_app::ui::Request::PinSession { seq, .. } => *seq,
        other => panic!("unexpected request: {other:?}"),
    };
    state.apply(Reply::SessionPinned {
        session_id: "ses-pin".to_owned(),
        seq: seq_c1,
        result: Err("first failed".to_owned()),
    });
    let updated_c2 = Session {
        id: "ses-pin".to_owned(),
        pinned_at: Some("2026-12-30T09:05:00Z".to_owned()),
        ..Default::default()
    };
    state.apply(Reply::SessionPinned {
        session_id: "ses-pin".to_owned(),
        seq: seq_c2,
        result: Ok(Box::new(updated_c2)),
    });
    assert_eq!(
        state
            .overview
            .store
            .session("ses-pin")
            .expect("session")
            .pinned_at
            .as_deref(),
        Some("2026-12-30T09:05:00Z")
    );
}
