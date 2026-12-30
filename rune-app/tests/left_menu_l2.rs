//! Integration tests for L2 left menu parity:
//! row content & hover controls, bot row 64 px height, SidebarFooter & SidebarOptionsMenu,
//! SidebarResizer pointer drag / double-press / clamp / persistence, pin plumbing & late replies,
//! wide Tab order, drawer resize, and hover damage.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::servers::Server;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceGitSummary, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::store::Saved;
use mahcode_app::model::types::Bot;
use mahcode_app::ui::sidebar::options::{
    ANCHOR_KEY as OPTIONS_BTN_KEY, MENU_KEY as OPTIONS_MENU_KEY,
};
use mahcode_app::ui::sidebar::resizer::{
    HANDLE_KEY, SIDEBAR_DEFAULT, SIDEBAR_MAX, SIDEBAR_MIN, clamp_sidebar_width,
};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

fn dump_text(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text.or(e.label))
        .collect::<Vec<_>>()
        .join(" | ")
}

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
        git: Some(WorkspaceGitSummary {
            branch: Some("feat/l2".into()),
            ahead: 2,
            behind: 1,
            dirty_files: 3,
            insertions: 14,
            deletions: 5,
        }),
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
fn row_content_branch_times_bot_height_and_hover_menu() {
    let now_iso = chrono::Utc::now().to_rfc3339();
    // Bot's own session in the sessions list gives the bot row its "just now" time
    // while staying excluded from SESSIONS.
    let bot_sess = Session {
        id: "bs1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Gardener".into()),
        status: "idle".into(),
        created_at: now_iso.clone(),
        updated_at: now_iso.clone(),
        last_message_at: Some(now_iso.clone()),
        ..Default::default()
    };
    let sess = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Watering plan".into()),
        status: "idle".into(),
        context_tokens: Some(40_000),
        context_window: Some(200_000),
        selected_model: Some("claude-code/sonnet".into()),
        created_at: now_iso.clone(),
        updated_at: now_iso.clone(),
        last_message_at: Some(now_iso),
        ..Default::default()
    };
    let state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![bot_sess, sess],
    );
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    // Bot row with role matches web height (64 px).
    let bot_rect = rect_of(&rt, "bot-b1");
    assert!(
        (bot_rect[3] - 64.0).abs() < 0.5,
        "bot row height={}",
        bot_rect[3]
    );

    // Project header shows branch, ahead/behind, and diff stats.
    let all_text = dump_text(&rt);
    assert!(all_text.contains("greenhouse"));
    assert!(all_text.contains("feat/l2"));
    assert!(all_text.contains("↑2"));
    assert!(all_text.contains("↓1"));
    assert!(all_text.contains("+14"));

    // Both bot row and session row show "just now" and context percentage.
    assert!(all_text.contains("Watering plan"));
    assert!(all_text.matches("just now").count() >= 2, "{all_text}");
    assert!(all_text.contains("20%"));

    // Hovering a bot row sets hovered_bot, reveals `…`, and does not cause whole-window damage.
    let (bx, by) = rt.find("bot-b1").expect("bot row present");
    rt.pointer_move(bx, by);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar.hovered_bot.as_deref(), Some("b1"));
    assert!(rt.find("bot-menu-b1").is_some());
    if let Some(hints) = rt.damage_hints() {
        assert!(
            hints.full_reason.is_none(),
            "row hover caused full-window damage: {:?}",
            hints.full_reason
        );
    }

    rt.click("bot-menu-b1");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.menu.is_some());
}

#[test]
fn footer_entries_wide_vs_drawer_and_options_menu() {
    let sess = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Watering plan".into()),
        status: "idle".into(),
        selected_model: Some("claude-code/sonnet".into()),
        created_at: "2026-12-30T00:00:00Z".into(),
        updated_at: "2026-12-30T00:00:00Z".into(),
        ..Default::default()
    };
    let state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![sess],
    );
    // Wide window: footer has Sidebar options button, no rail tiles, no dead Add project / + button.
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("sidebar-footer").is_some());
    assert!(rt.find(OPTIONS_BTN_KEY).is_some());
    assert!(rt.find("footer-automations").is_none());
    assert!(rt.find("footer-memories").is_none());
    assert!(rt.find("footer-settings").is_none());
    assert!(!dump_text(&rt).contains("Add project"));

    // Open SidebarOptionsMenu and change group_by / filter / show_models.
    rt.click(OPTIONS_BTN_KEY);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.options_open);
    assert!(rt.find(OPTIONS_MENU_KEY).is_some());
    assert!(dump_text(&rt).contains("Display options"));

    rt.click("opt-group-status");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "status"
    );

    rt.click("opt-filter-unread");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.filter,
        "unread"
    );
    rt.click("opt-filter-all");
    rt.frame(1.0 / 60.0);

    // Show models off removes `sonnet` chip from row text, on brings it back.
    assert!(dump_text(&rt).contains("sonnet"));
    rt.click("opt-show-models");
    for _ in 0..45 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.sidebar.store.ui_state.prefs.sidebar.show_models);
    assert!(
        !dump_text(&rt).contains("sonnet"),
        "unexpected sonnet in: {}",
        dump_text(&rt)
    );

    rt.click("opt-show-models");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.store.ui_state.prefs.sidebar.show_models);
    assert!(dump_text(&rt).contains("sonnet"));

    // Narrow drawer: footer has Automations, Memories, Sidebar options, Settings.
    let state_narrow = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    let mut rt_narrow = Runtime::new(state_narrow, ui::view, (390.0, 844.0), Env::new(true, 1.0));
    rt_narrow.frame(1.0 / 60.0);
    rt_narrow.update(|s: &mut State, tx| s.open_drawer(tx));
    for _ in 0..20 {
        rt_narrow.frame(1.0 / 60.0);
    }
    assert!(rt_narrow.find("footer-automations").is_some());
    assert!(rt_narrow.find("footer-memories").is_some());
    assert!(rt_narrow.find(OPTIONS_BTN_KEY).is_some());
    assert!(rt_narrow.find("footer-settings").is_some());
}

#[test]
fn sidebar_width_clamp_drag_double_press_clamp_and_persistence() {
    assert_eq!(clamp_sidebar_width(100.0, 1440.0), SIDEBAR_MIN);
    assert_eq!(clamp_sidebar_width(900.0, 1440.0), SIDEBAR_MAX);
    // Viewport 920 leaves max 920 - 480 = 440.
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

    // Hovering resizer does not cause full-window damage.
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

    // Real pointer drag +100 px updates sidebar-column width and saves pref.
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

    // Dragging and returning to start keeps the width unchanged.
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

    // Shrinking window to 900 clamps shown width (420) without overwriting saved pref (436);
    // growing back to 1440 restores 436.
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

    // Double press resets width to default and clears saved pref.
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

    // Keyboard resize via ArrowRight / Home and persistence round-trip via Saved.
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

    // Local fixture HTTP server for PATCH /api/sessions/s1.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let (req_tx, req_rx) = mpsc::channel::<(String, String)>();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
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

    // 1) Matching reply applies server's pinned_at.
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

    // 2) Failed reply rolls back pinned_at and shows a toast.
    state.toggle_pin_session("s1"); // unpin optimistically -> None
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

    // 3) Stale reply is ignored when a newer request is pending.
    state.toggle_pin_session("s1"); // unpin
    let req_stale = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let seq_stale = match req_stale {
        mahcode_app::ui::Request::PinSession { seq, .. } => seq,
        _ => unreachable!(),
    };
    state.toggle_pin_session("s1"); // re-pin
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

    // Open the drawer at 390 px: width is 92% = 358.8 px.
    rt.click("menu");
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.drawer.is_open());
    let w390 = rect_of(&rt, "drawer-panel")[2];
    assert!((w390 - 390.0 * 0.92).abs() < 0.5, "w390={w390}");

    // Resize inside narrow to 600 px: capped at 480 px (600 * 0.92 = 552 -> 480).
    rt.set_viewport((600.0, 844.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.drawer.is_open());
    let w600 = rect_of(&rt, "drawer-panel")[2];
    assert!((w600 - 480.0).abs() < 0.5, "w600={w600}");

    // Resize inside narrow to 400 px: 92% = 368 px.
    rt.set_viewport((400.0, 844.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    let w400 = rect_of(&rt, "drawer-panel")[2];
    assert!((w400 - 400.0 * 0.92).abs() < 0.5, "w400={w400}");

    // Resize to wide (1200x900): drawer goes away, wide rail + sidebar show.
    rt.set_viewport((1200.0, 900.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.find("drawer").is_none());
    assert!(rt.find("rail").is_some());
    assert!(rt.find("sidebar-column").is_some());
    assert!(!rt.state.drawer.is_open());

    // Resize back to narrow (390x844): drawer stays closed.
    rt.set_viewport((390.0, 844.0), 1.0);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.drawer.is_open());
    assert!(rt.find("drawer").is_none());
}

#[test]
fn footer_retry_sends_sidebar_refresh_all() {
    let (req_tx, req_rx) = mpsc::channel();
    let mut state = State::new("local".into(), req_tx);
    state.bots = vec![sample_bot()];
    state.bots_loaded = true;
    let (sb_tx, sb_rx) = mpsc::channel();
    state.sidebar.connect(sb_tx);
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(vec![sample_project()])));
    state.apply_sidebar(
        &Want::Workspaces("p1".into()),
        Ok(Data::Workspaces(vec![sample_workspace()])),
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(vec![])));
    state.apply_sidebar(&Want::Projects, Err("projects failed".to_owned()));

    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("footer-retry").is_some());

    rt.click("footer-retry");
    let cmd = sb_rx
        .recv_timeout(Duration::from_millis(500))
        .expect("footer-retry must send sidebar RefreshAll");
    assert!(matches!(
        cmd,
        mahcode_app::model::sidebar::worker::Command::RefreshAll
    ));
    let reqs: Vec<_> = req_rx.try_iter().collect();
    assert!(
        reqs.iter()
            .any(|r| matches!(r, mahcode_app::ui::Request::Bots))
            && reqs
                .iter()
                .any(|r| matches!(r, mahcode_app::ui::Request::Health))
            && reqs
                .iter()
                .any(|r| matches!(r, mahcode_app::ui::Request::BotOrder))
            && reqs
                .iter()
                .any(|r| matches!(r, mahcode_app::ui::Request::Models)),
        "footer-retry must also send State::retry requests: {reqs:?}"
    );
}

#[test]
fn options_menu_disabled_before_ui_state_loaded_and_save_error_shows_toast() {
    let mut state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    state.sidebar.store.ui_state_loaded = false;
    let (pref_tx, pref_rx) = mpsc::channel();
    state.preferences.connect(pref_tx);

    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.click(OPTIONS_BTN_KEY);
    rt.frame(1.0 / 60.0);

    assert!(rt.find("opt-ui-state-notice").is_some());
    rt.click("opt-group-status");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    assert!(
        pref_rx.try_recv().is_err(),
        "must not save before ui_state_loaded"
    );

    // Real Want::UiState reply sets ui_state_loaded = true.
    rt.update(|s: &mut State, _| {
        s.apply_sidebar(&Want::UiState, Ok(Data::UiState(Box::default())));
    });
    assert!(rt.state.sidebar.store.ui_state_loaded);
    rt.frame(1.0 / 60.0);
    rt.click("opt-group-status");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "status"
    );
    assert!(pref_rx.try_recv().is_ok());

    rt.update(|s: &mut State, _| {
        s.apply_preferences(mahcode_app::model::settings::types::StampedReply {
            generation: 0,
            reply: mahcode_app::model::settings::types::Reply::UiStateSaved(Err(
                mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "save failed".to_owned(),
                },
            )),
        });
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    let toast = rt
        .state
        .toast
        .as_ref()
        .expect("error toast on save failure");
    assert_eq!(toast.message, "save failed");
    assert_eq!(toast.tone, mahcode_app::ui::kit::ToastTone::Error);

    // Settings-originated UiStateSaved failure does NOT show a toast (Settings shows ui_state_error inline).
    rt.update(|s: &mut State, _| {
        s.dismiss_toast();
        s.set_status_bar_visible(false);
    });
    assert!(pref_rx.try_recv().is_ok());
    rt.update(|s: &mut State, _| {
        s.apply_preferences(mahcode_app::model::settings::types::StampedReply {
            generation: 0,
            reply: mahcode_app::model::settings::types::Reply::UiStateSaved(Err(
                mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "settings save failed".to_owned(),
                },
            )),
        });
    });
    assert!(
        rt.state.toast.is_none(),
        "Settings UiStateSaved failure must not show a toast"
    );
    assert_eq!(
        rt.state.app_settings.ui_state_error.as_deref(),
        Some("settings save failed")
    );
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

    // Two quick toggles before any reply arrives: confirmed value is None (unpinned).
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

    // Both fail (first is stale, second is latest): session must roll back to None (confirmed).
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

    // Case B: seq1 succeeds (pinned), then seq2 fails -> must roll back to seq1's server value!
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

    // Case C: seq1 fails, then seq2 succeeds -> ends at seq2's server value.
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
