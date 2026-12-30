//! Bot context menu tests in Rune's headless runtime with real pointer and keyboard events.

use std::sync::mpsc;

use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::types::Bot;
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

const WIDE: (f32, f32) = (1200.0, 820.0);

fn bot(id: &str, name: &str, project_id: &str, created_at: i64) -> Bot {
    Bot {
        id: id.to_owned(),
        session_id: format!("s-{id}"),
        name: name.to_owned(),
        kind: "project".to_owned(),
        created_at,
        details: mahcode_app::model::overview::types::BotDetails {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
        ..Bot::default()
    }
}

fn harness(size: (f32, f32)) -> Runtime<State> {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".to_owned(), tx);
    state.sidebar.store.projects = vec![Project {
        id: "p1".to_owned(),
        name: "garden".to_owned(),
        ..Project::default()
    }];
    state.sidebar.store.projects_loaded = true;
    state.sidebar.store.workspaces.insert(
        "p1".to_owned(),
        vec![Workspace {
            id: "w1".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Primary,
            name: "garden".to_owned(),
            ..Workspace::default()
        }],
    );
    state.apply(Reply::Bots(Ok(vec![
        bot("b1", "Alpha", "p1", 1),
        bot("b2", "Beta", "p1", 2),
        bot("b3", "Gamma", "p1", 3),
    ])));
    let mut spec = AppSpec::without_init("test", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn hover(rt: &mut Runtime<State>, key: &str) {
    let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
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

fn open_via_more(rt: &mut Runtime<State>, id: &str) {
    hover(rt, &format!("bot-{id}"));
    let (rect, _) = rt
        .presented(&format!("bot-menu-{id}"))
        .unwrap_or_else(|| panic!("missing bot-menu-{id}"));
    let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

#[test]
fn opens_from_more_button_and_copies_name_with_toast() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b1");
    assert!(rt.presented("bot-action-menu").is_some());
    assert!(rt.presented("bot-menu-item-prefs").is_some());
    assert!(rt.presented("bot-menu-item-copy").is_some());
    assert!(rt.presented("bot-menu-item-fork").is_some());
    assert!(rt.presented("bot-menu-item-up").is_some());
    assert!(rt.presented("bot-menu-item-down").is_some());

    rt.click("bot-menu-item-copy");
    settle(&mut rt);
    assert!(rt.presented("bot-action-menu").is_none());
    assert_eq!(
        rt.state.toast.as_ref().map(|t| t.message.as_str()),
        Some("Bot name copied")
    );
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-b1"));
}

#[test]
fn opens_on_right_click_and_closes_on_outside_press() {
    let mut rt = harness(WIDE);
    right_click(&mut rt, "bot-b2");
    assert!(rt.presented("bot-action-menu").is_some());

    // Click outside on empty canvas area.
    rt.pointer_move(900.0, 400.0);
    rt.pointer_down(900.0, 400.0);
    rt.pointer_up(900.0, 400.0);
    settle(&mut rt);
    assert!(rt.presented("bot-action-menu").is_none());
}

#[test]
fn keyboard_navigation_skips_disabled_and_escape_restores_focus() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b1");
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-item-prefs"));

    key(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-item-copy"));

    key(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-item-fork"));

    // Move up is disabled for the top bot (b1), so Down jumps to Move down.
    key(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-item-down"));

    key(&mut rt, Key::Home);
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-item-prefs"));

    key(&mut rt, Key::End);
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-item-down"));

    key(&mut rt, Key::Escape);
    assert!(rt.presented("bot-action-menu").is_none());
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-b1"));
}

#[test]
fn move_down_reorders_and_keeps_focus_on_moved_bot_menu_button() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b1");
    rt.click("bot-menu-item-down");
    settle(&mut rt);

    let order: Vec<&str> = rt.state.bots.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(order, vec!["b2", "b1", "b3"]);
    assert!(rt.presented("bot-action-menu").is_none());
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-b1"));
}

#[test]
fn menu_stays_inside_window_edges() {
    let mut rt = harness((360.0, 480.0));
    rt.click("menu");
    settle(&mut rt);
    open_via_more(&mut rt, "b3");
    let (rect, _) = rt
        .presented("bot-action-menu")
        .expect("menu should be visible");
    assert!(rect[0] >= 0.0, "left edge clipped: {rect:?}");
    assert!(rect[1] >= 0.0, "top edge clipped: {rect:?}");
    assert!(
        rect[0] + rect[2] <= 360.0 + 0.5,
        "right edge clipped: {rect:?}"
    );
    assert!(
        rect[1] + rect[3] <= 480.0 + 0.5,
        "bottom edge clipped: {rect:?}"
    );
}

/// Runs frames for `secs` of the app's clock.
fn pass(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / 0.1).round() as usize {
        rt.frame(0.1);
    }
}

#[test]
fn a_toast_leaves_by_itself() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b1");
    rt.click("bot-menu-item-copy");
    settle(&mut rt);
    assert!(rt.presented("toast-layer").is_some());

    pass(&mut rt, 3.0);
    assert!(rt.presented("toast-layer").is_some(), "gone too soon");
    pass(&mut rt, 1.0);
    settle(&mut rt);
    assert!(rt.presented("toast-layer").is_none(), "still there");
}

#[test]
fn a_hidden_menu_button_takes_no_tap_and_touch_screens_always_show_it() {
    let mut rt = harness(WIDE);
    let (row, _) = rt.presented("bot-b2").unwrap();
    // Where the button stands while it cannot be seen: the tap selects the bot.
    let (x, y) = (row[0] + row[2] - 16.0, row[1] + 20.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.presented("bot-action-menu").is_none());

    for id in ["b1", "b2", "b3"] {
        // A simulated mouse click puts the runtime back on a mouse, so say touch again.
        rt.set_touch_controls(true);
        settle(&mut rt);
        rt.click(&format!("bot-menu-{id}"));
        assert!(rt.state.sidebar.menu.is_some(), "{id}");
        settle(&mut rt);
        key(&mut rt, Key::Escape);
        // Let the closing menu leave.
        pass(&mut rt, 0.5);
    }
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
        .disabled
}

#[test]
fn the_menu_key_and_shift_f10_open_the_menu_and_focus_comes_back() {
    let mut rt = harness(WIDE);
    let shift_f10 = KeyEvent {
        key: Key::Function(10),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    let menu_key = KeyEvent {
        key: Key::ContextMenu,
        mods: Mods::default(),
    };
    for opener in [menu_key, shift_f10] {
        rt.update(|_, tx| tx.focus("bot-b2", true));
        settle(&mut rt);
        rt.key(opener);
        settle(&mut rt);
        let open = rt.state.sidebar.menu.as_ref().expect("no menu");
        assert_eq!(open.bot_id, "b2");
        key(&mut rt, Key::Escape);
        assert!(rt.state.sidebar.menu.is_none());
        assert_eq!(rt.presented_focus_key(), Some("bot-b2"));
    }
}

#[test]
fn the_ends_of_a_list_and_a_lone_bot_cannot_move() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b3");
    assert!(!disabled(&rt, "bot-menu-item-up"));
    assert!(disabled(&rt, "bot-menu-item-down"));
    key(&mut rt, Key::Escape);

    rt.update(|st, _| st.apply(Reply::Bots(Ok(vec![bot("b1", "Alpha", "p1", 1)]))));
    settle(&mut rt);
    open_via_more(&mut rt, "b1");
    assert!(disabled(&rt, "bot-menu-item-up"));
    assert!(disabled(&rt, "bot-menu-item-down"));
}

#[test]
fn a_menu_leaves_with_its_bot() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b2");
    rt.update(|st, _| {
        st.apply(Reply::Bots(Ok(vec![
            bot("b1", "Alpha", "p1", 1),
            bot("b3", "Gamma", "p1", 3),
        ])));
    });
    settle(&mut rt);
    assert!(rt.state.sidebar.menu.is_none());
    assert!(rt.presented("bot-action-menu").is_none());
}

#[test]
fn a_face_in_the_folded_strip_has_the_menu_too() {
    let mut rt = harness(WIDE);
    rt.click("bots:p1-head");
    settle(&mut rt);
    let (rect, _) = rt.presented("bot-b2").unwrap();
    let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert_eq!(
        rt.state.sidebar.menu.as_ref().expect("no menu").bot_id,
        "b2"
    );
}

#[test]
fn preferences_opens_the_right_bot_and_escape_returns_to_its_button() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b2");
    rt.click("bot-menu-item-prefs");
    settle(&mut rt);
    assert!(rt.presented("bot-action-menu").is_none());
    let open = rt.state.preferences.session.as_ref().expect("open dialog");
    assert_eq!(open.bot_id, "b2");
    // The chat on screen stays as it was.
    assert_eq!(rt.state.selected_bot_id(), None);

    key(&mut rt, Key::Escape);
    assert!(rt.state.preferences.session.is_none());
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-b2"));
}

#[test]
fn closing_the_fork_dialog_returns_to_the_menu_button() {
    let mut rt = harness(WIDE);
    open_via_more(&mut rt, "b2");
    rt.click("bot-menu-item-fork");
    settle(&mut rt);
    assert!(rt.state.sidebar.bot_dialog.is_some());

    key(&mut rt, Key::Escape);
    assert!(rt.state.sidebar.bot_dialog.is_none());
    assert_eq!(rt.presented_focus_key(), Some("bot-menu-b2"));
}
