//! Integration tests for L2 left menu parity:
//! row content & hover controls, SidebarFooter & SidebarOptionsMenu,
//! SidebarResizer width drag & persistence, and PinnedSessionsStrip pin/unpin & late replies.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceGitSummary, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::store::Saved;
use mahcode_app::model::types::Bot;
use mahcode_app::ui::frame::pinned_strip::pinned_sessions;
use mahcode_app::ui::sidebar::options::{
    ANCHOR_KEY as OPTIONS_BTN_KEY, MENU_KEY as OPTIONS_MENU_KEY,
};
use mahcode_app::ui::sidebar::resizer::{
    HANDLE_KEY, SIDEBAR_DEFAULT, SIDEBAR_MAX, SIDEBAR_MIN, clamp_sidebar_width,
};
use mahcode_app::ui::{self, State};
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
fn row_content_branch_times_and_bot_hover_menu() {
    let now_iso = chrono::Utc::now().to_rfc3339();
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
        vec![sess],
    );
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    // Project header shows branch, ahead/behind, and diff stats.
    let all_text = dump_text(&rt);
    assert!(all_text.contains("greenhouse"));
    assert!(all_text.contains("feat/l2"));
    assert!(all_text.contains("↑2"));
    assert!(all_text.contains("↓1"));
    assert!(all_text.contains("+14"));

    // Session row shows full relative time ("just now") and context percentage.
    assert!(all_text.contains("Watering plan"));
    assert!(all_text.contains("just now"));
    assert!(all_text.contains("20%"));

    // Hovering a bot row sets hovered_bot and reveals its `…` menu button.
    let (bx, by) = rt.find("bot-b1").expect("bot row present");
    rt.pointer_move(bx, by);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar.hovered_bot.as_deref(), Some("b1"));
    assert!(rt.find("bot-menu-b1").is_some());

    rt.click("bot-menu-b1");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.menu.is_some());
}

#[test]
fn footer_entries_wide_vs_drawer_and_options_menu() {
    let state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    // Wide window: footer has Sidebar options button, no rail tiles, no dead Add project button.
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find(OPTIONS_BTN_KEY).is_some());
    assert!(rt.find("footer-automations").is_none());
    assert!(rt.find("footer-memories").is_none());
    assert!(rt.find("footer-settings").is_none());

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

    rt.click("opt-show-models");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.sidebar.store.ui_state.prefs.sidebar.show_models);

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
fn sidebar_width_clamp_drag_double_click_and_persistence() {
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

    // Keyboard resize via ArrowRight / ArrowLeft / Home on the handle.
    rt.click(HANDLE_KEY);
    rt.frame(1.0 / 60.0);
    rt.key(key_ev(Key::Right));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar_width(1440.0), SIDEBAR_DEFAULT + 16.0);
    assert_eq!(rt.state.app_prefs.sidebar_width, Some(352));

    // Persistence round-trip via Saved.
    let saved_json = serde_json::to_string(&Saved {
        prefs: rt.state.app_prefs.clone(),
        ..Saved::default()
    })
    .unwrap();
    let decoded: Saved = serde_json::from_str(&saved_json).unwrap();
    assert_eq!(decoded.prefs.sidebar_width, Some(352));

    // Double-click (or Home) resets to default and clears saved width.
    rt.key(key_ev(Key::Home));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar_width(1440.0), SIDEBAR_DEFAULT);
    assert_eq!(rt.state.app_prefs.sidebar_width, None);
}

#[test]
fn pinned_strip_orders_opens_unpins_via_http_and_ignores_late_replies() {
    let s1 = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("First pinned".into()),
        status: "idle".into(),
        pinned_at: Some("2026-12-30T01:00:00Z".into()),
        created_at: "2026-12-30T00:00:00Z".into(),
        updated_at: "2026-12-30T01:00:00Z".into(),
        ..Default::default()
    };
    let s2 = Session {
        id: "s2".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Second pinned".into()),
        status: "idle".into(),
        pinned_at: Some("2026-12-30T02:00:00Z".into()),
        created_at: "2026-12-30T00:00:00Z".into(),
        updated_at: "2026-12-30T02:00:00Z".into(),
        ..Default::default()
    };
    let s_arch = Session {
        id: "s3".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Archived pinned".into()),
        status: "idle".into(),
        pinned_at: Some("2026-12-30T00:30:00Z".into()),
        archived_at: Some("2026-12-30T03:00:00Z".into()),
        ..Default::default()
    };
    let list = [s2.clone(), s_arch.clone(), s1.clone()];
    let ordered = pinned_sessions(&list);
    assert_eq!(
        ordered.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        vec!["s1", "s2"]
    );

    // Local fixture HTTP server for PATCH /api/sessions/{id}.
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
                    let resp_body = r#"{"id":"s1","project_id":"p1","title":"First pinned","status":"idle","pinned_at":null,"created_at":"2026-12-30T00:00:00Z","updated_at":"2026-12-30T01:00:00Z"}"#;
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
    state.apply_sidebar(
        &Want::Sessions,
        Ok(Data::Sessions(vec![s1.clone(), s2.clone(), s_arch])),
    );

    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("pinned-strip").is_some());
    assert!(rt.find("pinned-chip-s1").is_some());
    assert!(rt.find("pinned-chip-s2").is_some());
    assert!(rt.find("pinned-chip-s3").is_none());

    // Clicking chip opens the session and shows its unpin button.
    rt.click("pinned-chip-s1");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.managed.as_deref(), Some("s1"));
    assert!(rt.find("pinned-unpin-s1").is_some());
    while rx.try_recv().is_ok() {}

    // Clicking unpin sends PATCH /api/sessions/s1 with {"pinned":false}.
    rt.click("pinned-unpin-s1");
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
    assert!(
        line.starts_with("PATCH /api/sessions/s1 "),
        "unexpected line: {line}"
    );
    assert!(body.contains("\"pinned\":false"), "unexpected body: {body}");

    // Late-reply guard: issue a second toggle before applying the first reply -> first reply is ignored.
    rt.update(|s: &mut State, _| s.toggle_pin_session("s1"));
    rt.update(|s: &mut State, _| s.apply(reply));
    // s1 should still be pinned from the second toggle!
    assert!(
        rt.state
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
    let s1 = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Pinned task".into()),
        status: "idle".into(),
        pinned_at: Some("2026-12-30T01:00:00Z".into()),
        created_at: "2026-12-30T00:00:00Z".into(),
        updated_at: "2026-12-30T01:00:00Z".into(),
        ..Default::default()
    };
    let mut state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![s1],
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
    let i_pinned = pos("pinned-chip-s1");
    let i_draft = pos("draft");

    assert!(i_rail < i_rail_settings, "order={order:?}");
    assert!(i_rail_settings < i_sidebar, "order={order:?}");
    assert!(i_sidebar < i_options, "order={order:?}");
    assert!(i_options < i_resizer, "order={order:?}");
    assert!(i_resizer < i_header, "order={order:?}");
    assert!(i_header < i_pinned, "order={order:?}");
    assert!(i_pinned < i_draft, "order={order:?}");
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
