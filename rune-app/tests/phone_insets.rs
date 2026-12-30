//! Phone safe-area and on-screen keyboard inset tests (`tests/phone_insets.rs`).

mod frame_support;

use frame_support::Harness;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Runtime};
use std::sync::mpsc;

const PHONE: (f32, f32) = (390.0, 844.0);
const DESKTOP: (f32, f32) = (1440.0, 900.0);
const IPHONE_SAFE: [f32; 4] = [47.0, 0.0, 34.0, 0.0];
const KB: f32 = 300.0;

fn open_chat(name: &str, safe_area: [f32; 4]) -> Harness {
    let mut h = Harness::new(name, PHONE);
    h.rt.set_safe_area(safe_area);
    h.rt.frame(0.0);
    h.tap("menu");
    h.tap("bot-b1");
    h.serve();
    h
}

#[test]
fn server_bar_and_headers_clear_top_safe_area_on_phone() {
    let mut h = open_chat("pi_top_safe", IPHONE_SAFE);

    // Phone chat header sits below the 47pt top safe area.
    let phone_head = h.rect("phone-head");
    assert!(
        phone_head[1] >= 47.0,
        "phone-head must start at or below top safe area 47: {phone_head:?}"
    );

    // Drawer server bar sits below the 47pt top safe area.
    h.tap("menu");
    let server_bar = h.rect("server-bar");
    assert!(
        server_bar[1] >= 47.0,
        "drawer server-bar must clear top safe area 47: {server_bar:?}"
    );

    // Automations page header clears top safe area.
    h.tap("footer-automations");
    h.serve();
    let auto_menu = h.rect("auto-nav-menu");
    assert!(
        auto_menu[1] >= 47.0,
        "automations header button must clear top safe area 47: {auto_menu:?}"
    );

    // Memories page header clears top safe area.
    h.tap("auto-nav-menu");
    h.tap("footer-memories");
    h.serve();
    let mem_head = h.rect("memories-header");
    assert!(
        mem_head[1] >= 47.0,
        "memories header must clear top safe area 47: {mem_head:?}"
    );

    // App Settings phone bar clears top safe area.
    h.tap("memories-menu");
    h.tap("footer-settings");
    let settings_close = h.rect("app-settings-close");
    assert!(
        settings_close[1] >= 47.0,
        "app-settings header close must clear top safe area 47: {settings_close:?}"
    );
}

#[test]
fn connecting_screen_server_bar_clears_top_safe_area() {
    let (send, _requests) = mpsc::channel();
    let state = State::new(Source::Fixtures("/nonexistent".into()).name(), send);
    let mut spec = AppSpec::without_init("test", PHONE, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt: Runtime<State> = App::new(spec)
        .init(move || state)
        .headless_runtime(PHONE, rune::Env::new(true, 1.0));
    rt.set_safe_area(IPHONE_SAFE);
    rt.frame(0.0);

    let bar = rt
        .presented("server-bar")
        .expect("server-bar on connecting screen")
        .0;
    assert!(
        bar[1] >= 47.0,
        "connecting screen server-bar must clear top safe area 47: {bar:?}"
    );
}

#[test]
fn composer_and_drawer_footer_ride_above_safe_bottom_and_keyboard() {
    let mut h = open_chat("pi_composer", IPHONE_SAFE);

    // Closed keyboard: composer clears bottom safe area (844 - 34 = 810).
    let box_closed = h.rect("composer-box");
    let bottom_closed = box_closed[1] + box_closed[3];
    assert!(
        bottom_closed <= PHONE.1 - IPHONE_SAFE[2] + 0.5,
        "composer bottom {bottom_closed} must clear bottom safe area (<= 810)"
    );

    // Open keyboard (300pt): composer bottom moves above 844 - 300 = 544.
    h.rt.set_keyboard_inset(KB);
    h.rt.frame(0.016);
    let box_open = h.rect("composer-box");
    let bottom_open = box_open[1] + box_open[3];
    assert!(
        bottom_open <= PHONE.1 - KB + 0.5,
        "composer bottom {bottom_open} must be above keyboard (<= 544)"
    );
    assert!(
        bottom_open < bottom_closed - 200.0,
        "composer must move up with keyboard: closed={bottom_closed}, open={bottom_open}"
    );

    // No frames at rest with keyboard open.
    h.settle();
    assert!(
        !h.rt.animating(),
        "settled open keyboard must not animate at rest: {:?}",
        h.rt.animating_reasons()
    );
    assert!(
        !h.rt.frame(1.0 / 60.0),
        "settled open keyboard must produce 0 frames at rest"
    );

    // Drawer footer also rides above the keyboard when open.
    h.tap("menu");
    let footer_open = h.rect("footer-settings");
    assert!(
        footer_open[1] + footer_open[3] <= PHONE.1 - KB + 0.5,
        "drawer footer must ride above keyboard: {footer_open:?}"
    );

    // Close keyboard: composer returns to safe-bottom clearance.
    h.tap("drawer-backdrop");
    h.rt.set_keyboard_inset(0.0);
    h.rt.frame(0.016);
    let box_restored = h.rect("composer-box");
    assert!(
        (box_restored[1] + box_restored[3] - bottom_closed).abs() < 1.0,
        "composer should return to closed position: {box_restored:?} vs {box_closed:?}"
    );
}

#[test]
fn transcript_stays_at_bottom_when_keyboard_opens() {
    let mut h = open_chat("pi_scroll_pin", IPHONE_SAFE);
    assert!(
        h.state(|s| s.chats.get("s1").is_some_and(|c| c.at_bottom)),
        "chat should start at bottom"
    );

    h.rt.set_keyboard_inset(KB);
    h.rt.frame(0.016);
    h.rt.frame(0.032);

    assert!(
        h.state(|s| s.chats.get("s1").is_some_and(|c| c.at_bottom)),
        "chat must stay pinned to bottom when keyboard opens"
    );
}

#[test]
fn pairing_sheet_continue_button_visible_above_keyboard() {
    let mut h = open_chat("pi_pair", IPHONE_SAFE);
    h.rt.update(|s, _| s.open_pairing(None));
    h.rt.frame(0.016);

    let cont_closed = h.rect("pair-continue");
    assert!(
        cont_closed[1] + cont_closed[3] <= PHONE.1 - IPHONE_SAFE[2] + 0.5,
        "pair-continue must clear bottom safe area: {cont_closed:?}"
    );

    h.rt.set_keyboard_inset(KB);
    h.rt.frame(0.016);

    let cont_open = h.rect("pair-continue");
    let dialog_open = h.rect("pair-dialog");
    assert!(
        dialog_open[1] >= IPHONE_SAFE[0] - 0.5,
        "pair-dialog top must clear top safe area: {dialog_open:?}"
    );
    assert!(
        cont_open[1] + cont_open[3] <= PHONE.1 - KB + 0.5,
        "pair-continue bottom must sit above keyboard (<= 544): {cont_open:?}"
    );
}

#[test]
fn desktop_layout_unchanged_with_zero_insets() {
    let mut h = Harness::new("pi_desktop", DESKTOP);
    h.tap("bot-b1");
    h.serve();

    let rail_before = h.rect("rail");
    let bar_before = h.rect("server-bar");
    let composer_before = h.rect("composer-box");
    let status_before = h.rect("status-bar");

    h.rt.set_safe_area([0.0; 4]);
    h.rt.set_keyboard_inset(0.0);
    h.rt.frame(0.016);

    assert_eq!(h.rect("rail"), rail_before);
    assert_eq!(h.rect("server-bar"), bar_before);
    assert_eq!(h.rect("composer-box"), composer_before);
    assert_eq!(h.rect("status-bar"), status_before);
    assert_eq!(rail_before[1], 0.0);
}
