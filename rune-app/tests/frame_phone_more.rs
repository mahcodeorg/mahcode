//! The phone drawer's edges: long presses, stale menus, pages, and a drawer let go slowly.

mod frame_support;

use frame_support::Harness;
use mahcode_app::ui::ActivePage;
use rune::Key;

const PHONE: (f32, f32) = (390.0, 760.0);

fn open_chat(name: &str) -> Harness {
    let mut h = Harness::new(name, PHONE);
    h.tap("menu");
    h.tap("bot-b1");
    h.serve();
    h
}

#[test]
fn a_finger_held_before_it_moves_is_a_long_press_not_a_swipe() {
    let mut h = open_chat("fm_long");
    let t0 = h.clock;
    h.rt.touch(1, rune::TouchPhase::Started, 40.0, 300.0, t0);
    // Held for most of a second, then it moves sideways.
    h.rt.touch(1, rune::TouchPhase::Moved, 40.5, 300.0, t0 + 0.6);
    h.rt.frame(1.0 / 60.0);
    for i in 1..=10 {
        h.rt.touch(
            1,
            rune::TouchPhase::Moved,
            40.0 + 20.0 * i as f32,
            300.0,
            t0 + 0.6 + 0.016 * f64::from(i),
        );
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.touch(1, rune::TouchPhase::Ended, 240.0, 300.0, t0 + 0.8);
    h.settle();
    assert_eq!(
        h.drawer(),
        (false, false),
        "a long press hands the touch back"
    );
}

#[test]
fn a_quick_swipe_still_opens_it() {
    let mut h = open_chat("fm_quick");
    h.swipe((40.0, 300.0), (260.0, 300.0), 10, 0.2);
    assert_eq!(h.drawer(), (true, true));
}

#[test]
fn a_slow_close_short_of_forty_percent_springs_back_open() {
    let mut h = open_chat("fm_spring");
    h.click("menu");
    assert_eq!(h.drawer(), (true, true));
    // 30 % of the 359 px panel, slowly.
    h.swipe((300.0, 400.0), (192.0, 400.0), 12, 1.2);
    assert_eq!(h.drawer(), (true, true), "it stays open");
    assert!(h.shows("drawer-panel"));
    let panel = h.rect("drawer-panel");
    assert!(panel[0].abs() < 0.5, "back in place: {panel:?}");
}

#[test]
fn a_slow_close_past_forty_percent_closes_it() {
    let mut h = open_chat("fm_close");
    h.click("menu");
    h.swipe((300.0, 400.0), (100.0, 400.0), 12, 1.2);
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn selected_text_keeps_its_drag_until_it_is_cleared() {
    let mut h = open_chat("fm_selection");
    h.rt.update(|s, _| s.drawer_text_selection(true, false));
    h.swipe((40.0, 300.0), (260.0, 300.0), 10, 0.2);
    assert_eq!(h.drawer(), (false, false), "the selection handles move");
    h.rt.update(|s, _| s.drawer_text_selection(false, true));
    h.swipe((40.0, 300.0), (260.0, 300.0), 10, 0.2);
    assert_eq!(h.drawer(), (true, true));
}

#[test]
fn a_row_menu_in_the_drawer_takes_escape_first_and_never_blocks_swipes_afterwards() {
    let mut h = open_chat("fm_menu");
    h.tap("menu");
    h.tap("bot-menu-b1");
    assert!(h.state(|s| s.sidebar.menu.is_some()));
    h.key(Key::Escape);
    assert!(h.state(|s| s.sidebar.menu.is_none()), "the menu goes first");
    assert_eq!(h.drawer(), (true, true), "the drawer stays");
    h.key(Key::Escape);
    assert_eq!(h.drawer(), (false, false));
    h.swipe((40.0, 300.0), (260.0, 300.0), 10, 0.2);
    assert_eq!(h.drawer(), (true, true), "no stale menu blocks the swipe");
}

#[test]
fn closing_the_drawer_drops_a_row_menu_it_held() {
    let mut h = open_chat("fm_menu_tap");
    h.click("menu");
    h.click("bot-menu-b1");
    h.rt.update(|s, tx| s.close_drawer(tx));
    h.settle();
    assert!(h.state(|s| s.sidebar.menu.is_none()));
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_page_has_a_menu_button_and_the_drawer_leads_to_settings() {
    for (page, name) in [
        (ActivePage::Automations, "auto-nav-menu"),
        (ActivePage::Memories, "memories-menu"),
    ] {
        let mut h = Harness::new(&format!("fm_page_{name}"), PHONE);
        h.click("menu");
        h.click(match page {
            ActivePage::Automations => "footer-automations",
            _ => "footer-memories",
        });
        assert!(h.state(|s| s.active_page == page));
        h.click(name);
        assert_eq!(h.drawer(), (true, true), "the drawer opens over the page");
        assert!(
            h.state(|s| s.active_page == page),
            "the page stays under it"
        );
        h.click("footer-settings");
        assert!(
            h.state(|s| s.app_settings.open),
            "Settings, two taps from a page"
        );
    }
}

#[test]
fn a_swipe_on_a_page_opens_the_drawer() {
    let mut h = Harness::new("fm_page_swipe", PHONE);
    h.click("menu");
    h.click("footer-automations");
    h.swipe((40.0, 400.0), (260.0, 400.0), 10, 0.2);
    assert_eq!(h.drawer(), (true, true));
}

#[test]
fn the_footer_shows_icons_only_below_640_and_words_above() {
    let mut h = Harness::new("fm_words_phone", PHONE);
    h.click("menu");
    assert!(h.rect("footer-automations")[2] < 70.0, "icon only");
    let mut w = Harness::new("fm_words_tablet", (700.0, 800.0));
    w.click("menu");
    assert!(w.rect("footer-automations")[2] > 90.0, "icon and word");
    assert_eq!(w.text("footer-automations"), "Automations");
}

#[test]
fn growing_past_the_phone_layout_puts_the_drawer_away() {
    let mut h = open_chat("fm_grow");
    h.click("menu");
    assert_eq!(h.drawer(), (true, true));
    // The window grew: what the last view saw is now a wide window.
    h.rt.update(|s, _| s.drawer.observe(1200.0, false));
    h.settle();
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_new_server_puts_the_drawer_away() {
    use mahcode_app::model::servers::{Server, ServerList};
    let server = |id: &str| Server {
        id: id.into(),
        name: format!("Server {id}"),
        base_url: "http://127.0.0.1:1".into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    };
    let mut h = open_chat("fm_server");
    h.rt.update(|s, _| {
        s.servers = ServerList {
            selected: Some("a".into()),
            servers: vec![server("a"), server("b")],
            extra: Default::default(),
        };
        s.active_server_id = Some("a".into());
    });
    h.click("menu");
    assert_eq!(h.drawer(), (true, true));
    h.rt.update(|s, _| {
        s.switch_server_anyway("b");
    });
    h.settle();
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn the_open_drawer_runs_from_the_top_edge_to_the_bottom() {
    let mut h = open_chat("fm_full_height");
    h.tap("menu");
    assert_eq!(h.drawer(), (true, true));
    let panel = h.rect("drawer-panel");
    assert!(panel[1].abs() < 0.5, "no strip above the panel: {panel:?}");
    assert!(panel[1] + panel[3] >= PHONE.1 - 0.5, "{panel:?}");
}
