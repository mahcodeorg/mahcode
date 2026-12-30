//! The phone layout: the left menu is a drawer over the chat below 900 px.

mod frame_support;

use frame_support::Harness;
use rune::Key;

const PHONE: (f32, f32) = (390.0, 760.0);

fn open_chat(name: &str) -> Harness {
    let mut h = Harness::new(name, PHONE);
    // Nothing is open yet: the empty page with the menu button.
    h.tap("menu");
    h.tap("bot-b1");
    h.serve();
    h
}

#[test]
fn the_menu_button_opens_a_drawer_over_the_chat() {
    let mut h = Harness::new("fp_menu", PHONE);
    assert!(
        !h.shows("drawer-panel"),
        "the drawer is not drawn while shut"
    );
    h.click("menu");
    assert_eq!(h.drawer(), (true, true));
    let panel = h.rect("drawer-panel");
    assert!((panel[2] - 358.8).abs() < 0.5, "92 % of 390: {panel:?}");
    assert!(panel[0].abs() < 0.5, "{panel:?}");
    assert!(h.shows("bot-b1"), "the list is in the drawer");
}

#[test]
fn the_drawer_is_at_most_480_wide() {
    let mut h = Harness::new("fp_wide_drawer", (880.0, 700.0));
    h.click("menu");
    assert!((h.rect("drawer-panel")[2] - 480.0).abs() < 0.5);
}

#[test]
fn picking_a_chat_closes_the_drawer() {
    let mut h = open_chat("fp_pick");
    assert_eq!(h.drawer(), (false, false));
    assert!(!h.shows("drawer-panel"));
    assert_eq!(
        h.state(|s| s.selected_bot_id().map(str::to_owned)),
        Some("b1".into())
    );
}

#[test]
fn escape_closes_the_drawer() {
    let mut h = Harness::new("fp_escape", PHONE);
    h.click("menu");
    h.key(Key::Escape);
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_tap_beside_the_drawer_closes_it() {
    let mut h = Harness::new("fp_tap", PHONE);
    h.click("menu");
    h.rt.pointer_move(380.0, 400.0);
    h.rt.pointer_down(380.0, 400.0);
    h.rt.pointer_up(380.0, 400.0);
    h.settle();
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_swipe_right_in_the_left_half_opens_it_and_follows_the_finger() {
    let mut h = open_chat("fp_swipe_open");
    h.swipe_hold((40.0, 300.0), (140.0, 300.0), 10, 0.5, true);
    let panel = h.rect("drawer-panel");
    // The finger went 100 points: the panel is 358.8 wide and 100 of it is out.
    assert!((panel[0] + 358.8 - 100.0).abs() < 6.0, "{panel:?}");
    assert!(h.state(|s| s.drawer.is_dragging()));
    h.lift((140.0, 300.0));
    // 100 of 351 is under 40 %, and slow: it goes back.
    assert_eq!(h.drawer(), (false, false));

    h.swipe((40.0, 300.0), (200.0, 300.0), 10, 0.8);
    assert_eq!(h.drawer(), (true, true), "past 40 % opens");
}

#[test]
fn a_quick_flick_opens_it_from_a_short_swipe() {
    let mut h = open_chat("fp_flick");
    h.swipe((40.0, 300.0), (110.0, 300.0), 6, 0.08);
    assert_eq!(h.drawer(), (true, true));
}

#[test]
fn a_swipe_left_closes_it() {
    let mut h = Harness::new("fp_swipe_close", PHONE);
    h.tap("menu");
    h.swipe((300.0, 300.0), (100.0, 300.0), 10, 0.8);
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_swipe_that_starts_in_the_right_half_leaves_the_drawer_shut() {
    let mut h = open_chat("fp_right_half");
    h.swipe((300.0, 300.0), (380.0, 300.0), 10, 0.1);
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_vertical_swipe_does_not_open_it() {
    let mut h = open_chat("fp_vertical");
    h.swipe((40.0, 500.0), (60.0, 200.0), 10, 0.3);
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn a_mouse_drag_does_not_open_it() {
    let mut h = open_chat("fp_mouse");
    h.rt.pointer_move(40.0, 300.0);
    h.rt.pointer_down(40.0, 300.0);
    for i in 1..=10 {
        h.rt.pointer_move(40.0 + 20.0 * i as f32, 300.0);
    }
    h.rt.pointer_up(240.0, 300.0);
    h.settle();
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn the_message_box_keeps_its_own_drags() {
    let mut h = open_chat("fp_composer");
    let [x, y, _, hgt] = h.rect("composer-box");
    h.swipe(
        (x + 20.0, y + hgt / 2.0),
        (x + 220.0, y + hgt / 2.0),
        10,
        0.8,
    );
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn no_swipe_opens_it_while_settings_is_over_the_chat() {
    let mut h = open_chat("fp_overlay");
    h.rt.update(|s, _| s.open_app_settings(None));
    h.settle();
    h.swipe((40.0, 300.0), (240.0, 300.0), 10, 0.8);
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn settings_is_one_click_from_the_drawer_footer_with_a_chat_open() {
    let mut h = open_chat("fp_settings");
    h.click("menu");
    assert!(h.shows("footer-settings"));
    h.click("footer-settings");
    assert!(h.state(|s| s.app_settings.open));
    assert_eq!(
        h.drawer(),
        (false, false),
        "the drawer gives way to Settings"
    );
}

#[test]
fn automations_is_in_the_footer_too() {
    let mut h = Harness::new("fp_auto", PHONE);
    h.click("menu");
    h.click("footer-automations");
    assert!(h.state(|s| s.active_page == mahcode_app::ui::ActivePage::Automations));
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn memories_is_in_the_footer_too() {
    let mut h = Harness::new("fp_mem", PHONE);
    h.click("menu");
    h.click("footer-memories");
    assert!(h.state(|s| s.active_page == mahcode_app::ui::ActivePage::Memories));
    assert_eq!(h.drawer(), (false, false));
}

#[test]
fn the_phone_header_has_menu_avatar_dot_title_status_and_big_targets() {
    let h = open_chat("fp_header");
    assert!(h.shows("chat-head"));
    for key in ["menu", "overview-toggle"] {
        let r = h.rect(key);
        assert!(r[2] >= 44.0 && r[3] >= 44.0, "{key} {r:?}");
    }
    assert!(h.shows("phone-identity") && h.shows("phone-status-dot"));
    assert_eq!(h.text("phone-title"), "Gardener");
    assert_eq!(h.text("phone-status"), "Idle");
}

#[test]
fn the_send_button_stays_inside_the_message_box_at_360() {
    let mut h = Harness::new("fp_send360", (360.0, 740.0));
    h.click("menu");
    h.click("bot-b1");
    h.serve();
    let bx = h.rect("composer-box");
    let send = h.rect("send");
    assert!(
        send[0] + send[2] <= bx[0] + bx[2] + 0.5,
        "send {send:?} sticks out of {bx:?}"
    );
    assert!(send[0] >= bx[0]);
}
