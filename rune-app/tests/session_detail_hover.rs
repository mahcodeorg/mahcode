use std::sync::mpsc;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase};
use serde_json::json;

const PANEL: &str = "session-detail-panel";
const FIRST: &str = "sess-first";
const SECOND: &str = "sess-second";

fn fixture() -> Vec<Session> {
    serde_json::from_value(json!([
        {"id":"first", "workspace_id":"glass", "project_id":"garden", "title":"Water seedlings",
         "status":"running", "unread":true, "selected_model":"anthropic/claude-opus-5-5-high",
         "created_at":"2026-12-26T14:00:00Z", "last_message_at":"2026-12-26T15:15:00Z",
         "updated_at":"2026-12-26T15:15:00Z", "context_tokens":192000, "context_window":200000,
         "message_count":1234, "working_dir":"/srv/greenhouse/experiments/long/seedlings",
         "ttl_seconds":86400, "automation_id":"automate-id"},
        {"id":"second", "workspace_id":"glass", "project_id":"garden", "status":"idle"}
    ]))
    .unwrap()
}

fn screen(size: (f32, f32), dark: bool, sessions: Vec<Session>) -> Runtime<State> {
    let (send, _) = mpsc::channel();
    let mut state = State::new("sidebar-detail fixture".into(), send);
    state.bots_loaded = true;
    state.online = true;
    state.marks_read = true;
    state.apply_sidebar(
        &Want::Projects,
        Ok(Data::Projects(vec![Project {
            id: "garden".into(),
            name: "Greenhouse".into(),
            ..Project::default()
        }])),
    );
    state.apply_sidebar(
        &Want::Workspaces("garden".into()),
        Ok(Data::Workspaces(vec![Workspace {
            id: "glass".into(),
            name: "Glasshouse".into(),
            project_id: "garden".into(),
            kind: WorkspaceKind::Primary,
            ..Workspace::default()
        }])),
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
    let mut spec = AppSpec::without_init("Session hover detail", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .on_key_capture(ui::detail_key_capture)
        .init(move || state)
        .headless_runtime(size, Env::new(dark, 1.0));
    rt.set_system_reduced_motion(true);
    rt.set_wall_time(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_798_297_200));
    rt.frame(0.0);
    if size.0 < ui::NARROW {
        rt.update(|s, tx| s.open_drawer(tx));
        rt.frame(0.0);
    }
    rt
}

fn runtime() -> Runtime<State> {
    screen((1200.0, 800.0), true, fixture())
}

fn hover(rt: &mut Runtime<State>, key: &str) -> (f32, f32) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing row {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.0);
    (x, y)
}

fn shown(rt: &Runtime<State>) -> bool {
    rt.presented(PANEL).is_some()
}

fn open(rt: &mut Runtime<State>, key: &str) -> (f32, f32) {
    let point = hover(rt, key);
    rt.frame(0.351);
    assert!(shown(rt), "detail for {key} did not open");
    point
}

fn copy(rt: &Runtime<State>) -> String {
    let elements = rt.elements();
    let panel = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(PANEL))
        .unwrap();
    let prefix = format!("{}/", panel.path);
    elements
        .iter()
        .filter(|e| e.path.starts_with(&prefix))
        .filter_map(|e| e.text.as_deref())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A date as the card shows it, in the time zone of the machine.
fn local(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .unwrap()
        .with_timezone(&chrono::Local)
        .format("%b %-d, %Y, %I:%M %p")
        .to_string()
}

#[test]
fn delay_and_row_change() {
    let mut rt = runtime();
    hover(&mut rt, FIRST);
    rt.frame(0.349);
    assert!(!shown(&rt));
    rt.frame(0.002);
    assert!(copy(&rt).contains("Water seedlings"));
    assert!(rt.state.overview.store.session("first").unwrap().unread);
    hover(&mut rt, SECOND);
    assert!(!shown(&rt));
    rt.frame(0.351);
    assert!(copy(&rt).contains("Untitled session"));
}

#[test]
fn leave_closes() {
    let mut rt = runtime();
    open(&mut rt, FIRST);
    rt.pointer_move(1150.0, 390.0);
    rt.frame(0.0);
    assert!(!shown(&rt));
}

#[test]
fn primary_down_closes_before_release() {
    let mut rt = runtime();
    let (x, y) = open(&mut rt, FIRST);
    rt.pointer_down(x, y);
    rt.frame(0.0);
    assert!(!shown(&rt));
    rt.frame(0.500);
    assert!(!shown(&rt));
}

#[test]
fn escape_cancels_pending_and_open_card() {
    for delay in [0.100, 0.351] {
        let mut rt = runtime();
        hover(&mut rt, FIRST);
        rt.frame(delay);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.500);
        assert!(!shown(&rt));
    }
}

#[test]
fn touch_does_not_open() {
    let mut rt = runtime();
    let (x, y) = rt.find(FIRST).unwrap();
    rt.touch(1, TouchPhase::Started, x, y, 0.001);
    rt.frame(0.351);
    assert!(!shown(&rt));
    rt.touch(1, TouchPhase::Ended, x, y, 0.352);
    rt.frame(0.500);
    assert!(!shown(&rt));
}

#[test]
fn pen_does_not_open() {
    let mut rt = runtime();
    let (x, y) = rt.find(FIRST).unwrap();
    rt.pointer_move_with(x, y, rune::PointerKind::Pen, 3, None);
    rt.frame(0.0);
    rt.frame(0.400);
    assert!(!shown(&rt));
}

#[test]
fn delete_before_deadline() {
    let mut rt = runtime();
    hover(&mut rt, FIRST);
    rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionDeleted {
                session_id: "first".into(),
            },
        )]))
    });
    assert!(rt.state.overview.store.session("first").is_none());
    rt.update(|s, _| s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(fixture()))));
    assert!(rt.state.overview.store.session("first").is_none());
    rt.frame(0.500);
    assert!(!shown(&rt));
}

#[test]
fn live_copy_and_optional_rows() {
    let mut rt = runtime();
    open(&mut rt, FIRST);
    let facts = copy(&rt);
    for value in [
        "Water seedlings",
        "Running",
        "opus 5.5",
        "96%",
        "Created",
        &local("2026-12-26T14:00:00Z"),
        "Last message",
        &local("2026-12-26T15:15:00Z"),
        "Lifetime",
        "and counting",
        "Messages",
        "1,234",
        "Directory",
        "Auto-delete",
        "after 1d idle",
        "Automation",
        "automate",
    ] {
        assert!(facts.contains(value), "{value} missing from {facts}");
    }
    let mut sessions = fixture();
    sessions[0].title = Some("Harvest complete".into());
    rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionStatusChanged {
                session_id: "first".into(),
                status: "faulted".into(),
            },
        )]))
    });
    rt.frame(0.0);
    assert!(copy(&rt).contains("Failed"));
    sessions[0].status = "faulted".into();
    sessions[0].context_tokens = Some(210000);
    rt.update(|s, _| s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions))));
    rt.frame(0.0);
    let facts = copy(&rt);
    for value in [
        "Harvest complete",
        "Failed",
        "1h 15m",
        "Over the 200,000 token window (210,000 used)",
    ] {
        assert!(facts.contains(value), "{value} missing from {facts}");
    }
    assert!(!facts.contains('%'));
    open(&mut rt, SECOND);
    let facts = copy(&rt);
    assert!(facts.contains("None yet"));
    for label in [
        "Created",
        "Lifetime",
        "Messages",
        "Directory",
        "Auto-delete",
        "Parent",
        "Automation",
    ] {
        assert!(!facts.contains(label), "{label} unexpectedly shown");
    }
}

#[test]
fn keyboard_delay_blur_and_window_blur() {
    let mut rt = runtime();
    rt.update(|_, tx| tx.focus(FIRST, true));
    rt.frame(0.0);
    rt.frame(0.349);
    assert!(!shown(&rt));
    rt.frame(0.002);
    assert!(shown(&rt));
    rt.update(|_, tx| tx.blur());
    rt.frame(0.0);
    assert!(!shown(&rt));

    open(&mut rt, FIRST);
    rt.window_focus(false);
    rt.frame(0.0);
    assert!(!shown(&rt));
}

#[test]
fn right_press_opens_menu_and_blocks_detail() {
    let mut rt = runtime();
    let (x, y) = open(&mut rt, FIRST);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.sidebar.session_menu.is_some());
    assert!(!shown(&rt));
    rt.frame(0.500);
    assert!(!shown(&rt));
}

#[test]
fn folding_archiving_and_pages_remove_detail() {
    let changes: [fn(&mut State); 4] = [
        |s: &mut State| s.toggle_sidebar_fold("project:garden"),
        |s: &mut State| {
            let mut sessions = fixture();
            sessions[0].archived_at = Some("2026-12-26T17:00:00Z".into());
            s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
        },
        |s: &mut State| s.open_memories_page(),
        |s: &mut State| s.open_app_settings(None),
    ];
    for (name, change) in ["fold", "archive", "page", "dialog"]
        .into_iter()
        .zip(changes)
    {
        let mut rt = runtime();
        open(&mut rt, FIRST);
        rt.update(|s, _| change(s));
        rt.frame(0.0);
        assert!(!shown(&rt), "card stayed open after {name}");
        rt.frame(0.500);
        assert!(!shown(&rt), "card stayed open after {name}");
    }
}

#[test]
fn parent_uses_short_id_when_present() {
    let mut session = fixture().remove(0);
    session.parent_session_id = Some("parent-identifier".into());
    let rows = mahcode_app::model::sidebar::detail::facts(&session, 1_798_297_200_000);
    let parent = rows.iter().position(|row| row.label == "Parent").unwrap();
    assert_eq!(rows[parent].value, "parent-i");
    assert_eq!(rows[parent + 1].label, "Automation");
}

fn many_sessions() -> Vec<Session> {
    let mut sessions = fixture();
    sessions.extend(
        (0..32)
            .map(|i| Session {
                id: format!("extra-{i}"),
                title: Some(format!("Plant {i}")),
                status: "faulted".into(),
                created_at: "2026-12-25T14:00:00Z".into(),
                updated_at: "2026-12-25T15:15:00Z".into(),
                ..sessions[0].clone()
            })
            .collect::<Vec<_>>(),
    );
    sessions
}

#[test]
fn scrolling_the_row_away_closes() {
    let mut rt = screen((1200.0, 500.0), true, many_sessions());
    let (x, y) = open(&mut rt, FIRST);
    rt.wheel(x, y, -450.0);
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
    let [_, row_y, _, row_h] = rect(&rt, "sess-wrap-first");
    assert!(y < row_y || y >= row_y + row_h, "the wheel moved the row");
    assert!(!shown(&rt));
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}

fn close_to(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1.0,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn right_flipped_and_shifted_placement() {
    let mut rt = runtime();
    open(&mut rt, FIRST);
    let [x, y, w, _] = rect(&rt, "sess-wrap-first");
    let [left, top, width, _] = rect(&rt, PANEL);
    close_to(left, x + w + 8.0);
    close_to(top, y);
    close_to(width, 312.0);

    let mut rt = screen((390.0, 844.0), true, fixture());
    open(&mut rt, FIRST);
    close_to(rect(&rt, PANEL)[0], 8.0);

    let mut rt = screen((1200.0, 380.0), true, fixture());
    open(&mut rt, FIRST);
    let [_, top, _, height] = rect(&rt, PANEL);
    assert!(top < rect(&rt, "sess-wrap-first")[1]);
    close_to(top + height, 372.0);

    let mut rt = screen((1200.0, 250.0), true, fixture());
    rt.update(|_, tx| tx.scroll_to_instant("sidebar-scroll", 0.0, 120.0));
    rt.frame(0.0);
    open(&mut rt, FIRST);
    let [_, top, _, height] = rect(&rt, PANEL);
    close_to(top, 8.0);
    assert!(top + height <= 243.0);
}

#[test]
fn mouse_press_passes_through_flipped_card() {
    let mut rt = screen((390.0, 844.0), true, fixture());
    let (x, y) = open(&mut rt, FIRST);
    let [left, top, width, height] = rect(&rt, PANEL);
    assert!(x > left && x < left + width && y > top && y < top + height);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.managed_session_id(), Some("first"));
    assert!(!shown(&rt));
}

#[path = "session_detail_hover/pictures.rs"]
mod pictures;

#[test]
fn one_wake_then_rest() {
    let mut rt = screen((1200.0, 800.0), true, vec![fixture().remove(1)]);
    hover(&mut rt, SECOND);
    assert!(!shown(&rt));
    let wake = rt.next_wake().expect("the pending hover wakes the runtime");
    assert!(
        wake.as_secs_f64() > 0.30 && wake.as_secs_f64() <= 0.351,
        "{wake:?}"
    );
    rt.frame(0.351);
    assert!(shown(&rt));
    assert!(!rt.step_headless(0.0));
    assert_eq!(rt.next_wake(), None);
}

#[test]
fn row_drag_and_resize_open_nothing() {
    let mut rt = runtime();
    let (x, y) = rt.find(FIRST).unwrap();
    let (other_x, other_y) = rt.find(SECOND).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(other_x, other_y);
    rt.frame(0.0);
    rt.frame(0.500);
    assert!(!shown(&rt), "card opened during a row drag");

    let mut rt = runtime();
    let (x, y) = rt.find("sidebar-resizer").unwrap();
    let (row_x, row_y) = rt.find(FIRST).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(row_x, row_y);
    rt.frame(0.0);
    rt.frame(0.500);
    assert!(!shown(&rt), "card opened during a sidebar resize");
}

/// A live list can make the row a child session, which the sidebar does not list.
#[test]
fn a_row_filtered_out_closes() {
    for keyboard in [false, true] {
        let mut rt = runtime();
        if keyboard {
            rt.update(|_, tx| tx.focus(FIRST, true));
            rt.frame(0.0);
            rt.frame(0.351);
            assert!(shown(&rt));
        } else {
            open(&mut rt, FIRST);
        }
        let mut sessions = fixture();
        sessions[0].parent_session_id = Some("second".into());
        rt.update(|s, _| s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions))));
        rt.frame(0.0);
        assert!(rt.state.overview.store.session("first").is_some());
        assert!(!shown(&rt), "keyboard: {keyboard}");
    }
}
