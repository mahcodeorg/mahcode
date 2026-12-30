//! The wide window: rail, header bar, and Settings one click away.

mod frame_support;

use frame_support::Harness;

const WIDE: (f32, f32) = (1440.0, 900.0);

#[test]
fn the_rail_is_49_wide_icons_only_with_automations_memories_and_settings() {
    let h = Harness::new("fw_rail", WIDE);
    assert!(h.shows("rail"));
    assert!((h.rect("rail")[2] - 49.0).abs() < 0.5, "w-[49px]");
    for key in ["rail-automations", "rail-memories", "rail-settings"] {
        let r = h.rect(key);
        assert!(
            (r[2] - 32.0).abs() < 0.5 && (r[3] - 32.0).abs() < 0.5,
            "{key} {r:?}"
        );
        assert!(r[0] + r[2] <= 49.0, "{key} stays in the rail");
    }
    // No words on the rail: the names are tooltips and labels only.
    let rail = h.rect("rail");
    let texts: Vec<_> =
        h.rt.elements()
            .iter()
            .filter(|e| e.text.as_deref().is_some_and(|t| !t.is_empty()))
            .filter(|e| e.rect[0] + e.rect[2] <= rail[2] + 0.5)
            .map(|e| (e.text.clone(), e.rect))
            .collect();
    assert!(texts.is_empty(), "the rail shows no text: {texts:?}");
    assert!(h.rect("rail-memories")[1] > h.rect("rail-automations")[1]);
    // Settings sits at the bottom, in a 41 px strip, Automations at the top.
    let settings = h.rect("rail-settings");
    assert!(settings[1] > h.rect("rail-automations")[1] + 300.0);
    assert!(
        settings[1] + settings[3] <= 900.0 && settings[1] + settings[3] > 860.0,
        "{settings:?}"
    );
}

#[test]
fn the_auto_tile_opens_the_automations_page_and_marks_itself() {
    let mut h = Harness::new("fw_auto", WIDE);
    h.click("rail-automations");
    assert!(h.state(|s| s.active_page == mahcode_app::ui::ActivePage::Automations));
    assert!(
        h.shows("rail-automations-bar"),
        "the edge bar marks it active"
    );
    assert_eq!(h.text("header-bar-title"), "Automations");
}

#[test]
fn the_memory_tile_opens_the_memories_page_and_marks_itself() {
    let mut h = Harness::new("fw_memory", WIDE);
    h.click("rail-memories");
    assert!(h.state(|s| s.active_page == mahcode_app::ui::ActivePage::Memories));
    assert!(h.shows("rail-memories-bar"), "the edge bar marks it active");
    assert_eq!(h.text("header-bar-title"), "Memories");
}

#[test]
fn settings_is_one_click_from_the_rail_with_the_menu_hidden() {
    let mut h = Harness::new("fw_settings_hidden", WIDE);
    h.click("show-sidebar");
    assert!(!h.shows("sidebar-tabs"), "the left menu is folded");
    assert!(h.shows("rail-settings"), "the rail stays");
    h.click("rail-settings");
    assert!(h.state(|s| s.app_settings.open));
}

#[test]
fn the_header_bar_folds_and_unfolds_the_menu() {
    let mut h = Harness::new("fw_fold", WIDE);
    assert!(h.shows("sidebar-tabs"));
    assert_eq!(h.rect("header-bar")[3], 40.0);
    h.click("show-sidebar");
    assert!(!h.shows("sidebar-tabs"));
    h.click("show-sidebar");
    assert!(h.shows("sidebar-tabs"));
}

#[test]
fn the_header_bar_sits_over_the_chat_column_and_the_menu_runs_from_the_top() {
    let mut h = Harness::new("fw_columns", WIDE);
    let bar = h.rect("header-bar");
    let chat = h.rect("chat-column");
    assert!(
        (bar[0] - chat[0]).abs() < 0.5,
        "same left edge: {bar:?} {chat:?}"
    );
    assert!(
        (bar[0] - (49.0 + 340.0)).abs() < 0.5,
        "after rail and menu: {bar:?}"
    );
    assert!(
        (bar[2] - chat[2]).abs() < 0.5,
        "same width: {bar:?} {chat:?}"
    );
    assert!(bar[1].abs() < 0.5, "bar at the top: {bar:?}");
    // Rail and menu run the whole height; the server row is the first thing in the menu.
    let side = h.rect("sidebar-column");
    assert!(side[1].abs() < 0.5 && side[0] == 49.0, "{side:?}");
    assert!(
        (side[3] - (900.0 - 24.0)).abs() < 0.5,
        "down to the status bar: {side:?}"
    );
    // Only the window buttons' room (macOS) may sit above the server row.
    let room = if h.shows("sidebar-titlebar") {
        h.rect("sidebar-titlebar")[3]
    } else {
        0.0
    };
    assert!((h.rect("server-bar-wrap")[1] - room).abs() < 0.5);
    assert!(
        h.rect("rail-automations")[1] < room + 20.0,
        "first icon at the top"
    );
    // Folded: the bar moves to the rail's edge and keeps the toggle at its left.
    h.click("show-sidebar");
    let bar = h.rect("header-bar");
    assert!((bar[0] - 49.0).abs() < 0.5, "{bar:?}");
    assert!((h.rect("chat-column")[0] - 49.0).abs() < 0.5);
    // At the bar's left (past the window buttons on macOS).
    let toggle = h.rect("show-sidebar");
    assert!(
        toggle[0] >= bar[0] && toggle[0] < bar[0] + 100.0,
        "{toggle:?}"
    );
}

#[test]
fn the_header_bars_right_side_is_empty_and_the_overview_button_is_in_the_chat_header() {
    let mut h = Harness::new("fw_header_right", WIDE);
    h.click("bot-b1");
    h.serve();
    let bar = h.rect("header-bar");
    let toggle = h.rect("overview-toggle");
    assert!(
        toggle[1] >= bar[1] + bar[3],
        "the button is under the bar, in the chat's own header: {toggle:?} {bar:?}"
    );
}

#[test]
fn the_card_floats_beside_the_chat_only_when_the_column_holds_it() {
    use mahcode_app::ui::overview::{Place, place_in_window};
    // Column = window - rail (49) - sidebar when shown; web: 768 + 264 + 3 * 16 = 1080.
    assert_eq!(place_in_window(1500.0, false, true), Place::Beside);
    // 1440 - 49 - 340 = 1051: a popover, as on the web at that size.
    assert_eq!(place_in_window(1440.0, false, true), Place::Over);
    assert_eq!(place_in_window(1300.0, false, false), Place::Beside);
    assert_eq!(place_in_window(1100.0, false, true), Place::Over);
    assert_eq!(place_in_window(500.0, true, true), Place::Page);
}

#[test]
fn the_overview_button_is_there_only_with_a_bot_open() {
    let mut h = Harness::new("fw_overview", WIDE);
    assert!(!h.shows("overview-toggle"));
    h.click("bot-b1");
    h.serve();
    assert!(h.shows("overview-toggle"));
    assert_eq!(h.text("header-bar-title"), "Gardener");
    let before = h.state(|s| {
        s.overview
            .open_in(mahcode_app::ui::overview::place_in_window(
                1440.0, false, true,
            ))
    });
    h.click("overview-toggle");
    let after = h.state(|s| {
        s.overview
            .open_in(mahcode_app::ui::overview::place_in_window(
                1440.0, false, true,
            ))
    });
    assert_ne!(before, after);
}

#[test]
fn a_wide_window_has_no_menu_button_or_drawer() {
    let h = Harness::new("fw_nodrawer", WIDE);
    assert!(!h.shows("menu"));
    assert!(!h.shows("drawer-panel"));
}
