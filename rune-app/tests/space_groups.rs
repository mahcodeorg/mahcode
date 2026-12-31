//! The checkout's own row where the list has no project card: grouped by status, or not grouped.
//! It is there, its menu opens, it offers no "Delete…", and its sessions stand below it once.

#[path = "create_support/mod.rs"]
mod create_support;
#[path = "space_support/mod.rs"]
mod space_support;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::ui::sidebar::space_menu::MENU_KEY;
use rune::Key;
use serde_json::Value;
use space_support::*;

const WATER: &str = "Water the beds";
const PRUNE: &str = "Prune the vines";

fn session(id: &str, title: &str, workspace: &str) -> Session {
    let mut json: Value = session_json(id, Some(workspace), None);
    json["title"] = title.into();
    serde_json::from_value(json).expect("a session")
}

/// Two sessions in the checkout, one in the worktree, listed by `by`.
fn grouped(size: (f32, f32), by: &'static str) -> (Server, Window) {
    let server = Server::start();
    let mut w = open(&server, size);
    let sessions = vec![
        session("a", WATER, "w1"),
        session("b", PRUNE, "w1"),
        session("c", "Check the sensors", "w2"),
    ];
    w.rt.update(|s, _| {
        s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
        s.set_sidebar_group_by(by);
    });
    w.settle();
    (server, w)
}

fn times(w: &Window, title: &str) -> usize {
    w.rt.elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(title))
        .count()
}

fn top(w: &Window, key: &str) -> f32 {
    w.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0[1]
}

fn row_and_sessions(w: &Window) {
    assert!(w.shows("wt-wrap-w1"), "the checkout has a row");
    for (key, title) in [("sess-wrap-a", WATER), ("sess-wrap-b", PRUNE)] {
        assert_eq!(times(w, title), 1, "{title} is listed once");
        assert!(
            top(w, "wt-wrap-w1") < top(w, key),
            "{title} stands below the row"
        );
    }
}

fn menu_has_no_delete(w: &Window) {
    let entries = words(w, MENU_KEY);
    assert!(entries.iter().any(|x| x == "Open"), "{entries:?}");
    assert!(entries.iter().any(|x| x == "New session here"));
    assert!(!entries.iter().any(|x| x == "Delete…"), "{entries:?}");
}

#[test]
fn the_checkout_has_a_row_with_its_sessions_below_once() {
    for by in ["status", "none"] {
        let (_server, w) = grouped(WIDE, by);
        row_and_sessions(&w);
        // The worktree's session is not pulled under the checkout.
        assert_eq!(times(&w, "Check the sensors"), 1, "{by}");
    }
}

#[test]
fn its_menu_opens_by_right_click_and_by_the_button_and_has_no_delete() {
    for by in ["status", "none"] {
        let (_server, mut w) = grouped(WIDE, by);
        right_click(&mut w, "wt-wrap-w1");
        assert!(w.shows(MENU_KEY), "{by}: right click");
        menu_has_no_delete(&w);
        w.press(Key::Escape);
        assert!(closed(&mut w, MENU_KEY));

        hover(&mut w, "wt-wrap-w1");
        w.click("space-menu-w1");
        assert!(w.shows(MENU_KEY), "{by}: the button");
        menu_has_no_delete(&w);
        w.press(Key::Escape);
        assert!(closed(&mut w, MENU_KEY));
        // Opening and closing the menu leaves the list as it was.
        row_and_sessions(&w);
    }
}

#[test]
fn on_a_phone_a_held_finger_opens_it_and_the_row_fits() {
    for by in ["status", "none"] {
        let (_server, mut w) = grouped(PHONE, by);
        w.click("menu");
        row_and_sessions(&w);
        long_press(&mut w, "wt-wrap-w1");
        assert!(w.shows(MENU_KEY), "{by}");
        menu_has_no_delete(&w);
        let (rect, _) = w.rt.presented(MENU_KEY).expect("the menu");
        assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= PHONE.0, "{rect:?}");
    }
}

#[test]
fn new_session_here_in_a_status_list_opens_a_draft_in_the_checkout() {
    let (_server, mut w) = grouped(WIDE, "status");
    right_click(&mut w, "wt-wrap-w1");
    w.click("space-menu-item-new-session");
    let t = w.rt.state.new_session_target().expect("a draft");
    assert_eq!(t.workspace_id.as_deref(), Some("w1"));
}
