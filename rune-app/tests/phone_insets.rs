//! Phone safe-area and on-screen keyboard inset tests (`tests/phone_insets.rs`).

mod frame_support;

use mahcode_app::model::context;
use mahcode_app::model::source::Source;

use frame_support::Harness;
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

    // No transition/fade started when keyboard opens, and 0 frames once settled at rest.
    assert!(
        h.rt.animating_reasons().is_empty(),
        "keyboard inset change must not start transitions or animations: {:?}",
        h.rt.animating_reasons()
    );
    h.settle();
    assert!(!h.rt.animating(), "settled open keyboard must not animate");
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
    let composer_top = h.rect("composer-box")[1];
    let scroll_wrap = h.rect("chat-scroll-wrap");
    assert!(
        scroll_wrap[1] + scroll_wrap[3] <= composer_top + 1.0,
        "transcript viewport bottom ({}) must stay above composer top ({composer_top})",
        scroll_wrap[1] + scroll_wrap[3]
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
    let link_open = h.rect("pair-link");
    assert!(
        dialog_open[1] >= IPHONE_SAFE[0] - 0.5,
        "pair-dialog top must clear top safe area: {dialog_open:?}"
    );
    assert!(
        link_open[1] >= dialog_open[1] && link_open[1] + link_open[3] <= cont_open[1],
        "pair-link {link_open:?} must stay inside visible sheet {dialog_open:?} above {cont_open:?}"
    );
    assert!(
        cont_open[1] + cont_open[3] <= PHONE.1 - KB + 0.5,
        "pair-continue bottom must sit above keyboard (<= 544): {cont_open:?}"
    );
}

#[test]
fn short_phone_360x640_pairing_sheet_fits_above_keyboard() {
    let mut h = Harness::new("pi_short_phone", (360.0, 640.0));
    h.rt.set_safe_area([24.0, 0.0, 0.0, 0.0]);
    h.rt.update(|s, _| s.open_pairing(None));
    h.rt.set_keyboard_inset(KB);
    h.rt.frame(1.0 / 60.0);

    let dialog = h.rect("pair-dialog");
    let link = h.rect("pair-link");
    let cont = h.rect("pair-continue");
    assert!(
        dialog[1] >= 24.0 - 0.5,
        "short phone dialog must clear top safe area: {dialog:?}"
    );
    assert!(
        link[1] >= dialog[1] && link[1] < cont[1],
        "pair-link {link:?} must remain visible above footer {cont:?} in {dialog:?}"
    );
    assert!(
        cont[1] + cont[3] <= 640.0 - KB + 0.5,
        "pair-continue must sit above 300pt keyboard (<= 340): {cont:?}"
    );
}

#[test]
fn auth_notice_clears_top_safe_area_without_double_padding() {
    let mut h = open_chat("pi_auth", IPHONE_SAFE);
    h.rt.update(|s, _| {
        s.auth = mahcode_app::model::auth::AuthState::TokenRejected;
    });
    h.rt.frame(1.0 / 60.0);

    let notice = h.rect("auth-notice");
    let phone_head = h.rect("phone-head");
    assert!(
        notice[1] >= IPHONE_SAFE[0] - 0.5,
        "auth-notice must start below top safe area 47: {notice:?}"
    );
    assert!(
        (phone_head[1] - (notice[1] + notice[3])).abs() < 2.0,
        "phone-head {phone_head:?} must sit directly below auth-notice {notice:?} (no double padding)"
    );
}

#[test]
fn landscape_safe_area_pads_left_and_right() {
    let mut h = Harness::new("pi_landscape", (844.0, 390.0));
    h.rt.set_safe_area([0.0, 47.0, 21.0, 47.0]);
    h.rt.frame(1.0 / 60.0);
    h.tap("menu");
    h.tap("bot-b1");
    h.serve();

    let head = h.rect("phone-head");
    let composer = h.rect("composer-box");
    assert!(
        head[0] >= 47.0 - 0.5,
        "phone-head left must clear 47pt left inset: {head:?}"
    );
    assert!(
        head[0] + head[2] <= 844.0 - 47.0 + 0.5,
        "phone-head right must clear 47pt right inset: {head:?}"
    );
    assert!(
        composer[0] >= 47.0 - 0.5 && composer[0] + composer[2] <= 844.0 - 47.0 + 0.5,
        "composer-box must clear left/right insets: {composer:?}"
    );

    h.tap("menu");
    let bar = h.rect("server-bar");
    assert!(
        bar[0] >= 47.0 - 0.5,
        "drawer server-bar must clear 47pt left inset: {bar:?}"
    );
}

#[test]
fn wide_layout_clears_top_safe_area() {
    let mut h = Harness::new("pi_wide_top", (1024.0, 768.0));
    h.rt.set_safe_area([24.0, 0.0, 0.0, 0.0]);
    h.rt.frame(1.0 / 60.0);

    let rail_btn = h.rect("rail-automations");
    let bar = h.rect("server-bar");
    let header_btn = h.rect("show-sidebar");
    assert!(
        rail_btn[1] >= 24.0 - 0.5,
        "wide rail button must clear 24pt top safe area: {rail_btn:?}"
    );
    assert!(
        bar[1] >= 24.0 - 0.5,
        "wide server-bar must clear 24pt top safe area: {bar:?}"
    );
    assert!(
        header_btn[1] >= 24.0 - 0.5,
        "wide header-bar button must clear 24pt top safe area: {header_btn:?}"
    );
}

#[test]
fn picker_and_toast_ride_above_keyboard() {
    let mut h = open_chat("pi_picker_toast", IPHONE_SAFE);
    h.rt.update(|s, tx| {
        s.show_toast("Saved", mahcode_app::ui::kit::ToastTone::Info);
        s.open_picker(tx);
    });
    h.rt.set_keyboard_inset(KB);
    h.rt.frame(1.0 / 60.0);

    let picker = h.rect("picker");
    let toast = h.rect("toast-layer");
    assert!(
        picker[1] >= IPHONE_SAFE[0] - 0.5,
        "picker top must clear top safe area: {picker:?}"
    );
    assert!(
        picker[1] + picker[3] <= PHONE.1 - KB + 0.5,
        "picker bottom must sit above keyboard (<= 544): {picker:?}"
    );
    assert!(
        toast[1] + toast[3] <= PHONE.1 - KB + 0.5,
        "toast must sit above keyboard (<= 544): {toast:?}"
    );
}

#[test]
fn desktop_layout_unchanged_with_zero_insets() {
    let mut h = Harness::new("pi_desktop", DESKTOP);
    h.tap("bot-b1");
    h.serve();

    // Exact 1440x900 baseline rects measured on parent commit db2c043b.
    assert_eq!(h.rect("rail"), [0.0, 0.0, 49.0, 876.0]);
    assert_eq!(h.rect("server-bar"), [57.0, 48.0, 320.0, 32.0]);
    assert_eq!(h.rect("composer-box"), [546.5, 768.0, 732.0, 96.0]);
    assert_eq!(h.rect("status-bar"), [0.0, 876.0, 1440.0, 24.0]);
    assert_eq!(h.rect("tab-strip"), [385.0, 0.0, 1055.0, 40.0]);
}

#[test]
fn wide_bottom_and_side_insets_and_picker_width_in_landscape() {
    // Landscape phone/tablet (932x430, safe: 0/59/21/59): status bar clears bottom 21 and side 59,
    // and model picker stays inside chat column without overlapping the left menu.
    let mut h = Harness::new("pi_wide_land", (932.0, 430.0));
    h.rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    h.tap("bot-b1");
    h.serve();

    let bar = h.rect("status-bar");
    assert!((bar[1] + bar[3] - (430.0 - 21.0)).abs() < 0.5, "{bar:?}");
    let host = h.rect("status-bar-host");
    assert!(
        host[0] >= 59.0,
        "status bar left content clears notch: {host:?}"
    );
    h.rt.update(|s, _| {
        s.health = Some(mahcode_app::model::app_prefs::HealthInfo {
            version: "1.2.3".into(),
            ..Default::default()
        });
    });
    h.settle();
    let ver_btn = h.rect("status-bar-version");
    assert!(
        ver_btn[0] + ver_btn[2] <= 932.0 - 59.0 + 0.5,
        "status bar right edge clears right safe area: {ver_btn:?}"
    );
    let footer = h.rect("sidebar-options-btn");
    assert!(
        footer[1] + footer[3] <= 430.0 - 21.0 + 0.5,
        "wide left menu footer clears bottom inset 21: {footer:?}"
    );
    let comp = h.rect("composer-box");
    assert!(
        comp[1] + comp[3] <= bar[1] + 0.5,
        "composer above status bar: {comp:?} {bar:?}"
    );

    h.rt.update(|s, tx| s.open_picker(tx));
    h.settle();
    let picker = h.rect("picker");
    let sidebar = h.rect("sidebar-scroll");
    assert!(
        picker[0] >= sidebar[0] + sidebar[2] - 0.5,
        "picker must not cover left menu: picker={picker:?} sidebar={sidebar:?}"
    );
    assert!(
        picker[0] + picker[2] <= 932.0 - 59.0 + 0.5,
        "picker width must clear right safe area: picker={picker:?}"
    );

    // iPad-like (1024x768, safe: 24/0/20/0): no double bottom inset on composer, and rail clears 20pt when bar hidden.
    let mut ipad = Harness::new("pi_ipad", (1024.0, 768.0));
    ipad.rt.set_safe_area([24.0, 0.0, 20.0, 0.0]);
    ipad.tap("bot-b1");
    ipad.serve();
    let ipad_bar = ipad.rect("status-bar");
    assert!(
        (ipad_bar[1] + ipad_bar[3] - 748.0).abs() < 0.5,
        "{ipad_bar:?}"
    );
    let ipad_comp = ipad.rect("composer-box");
    // Composer bottom should be ~12pt (space::M) above status bar top (724), not 20pt extra.
    let gap = ipad_bar[1] - (ipad_comp[1] + ipad_comp[3]);
    assert!(
        (gap - 12.0).abs() < 1.0,
        "no double bottom inset on wide composer (expected ~12pt, got {gap}): comp={ipad_comp:?} bar={ipad_bar:?}"
    );
    // iPad with keyboard open hides status bar and keeps composer above keyboard.
    ipad.rt.set_keyboard_inset(KB);
    ipad.settle();
    assert!(!ipad.shows("status-bar"));
    let ipad_comp_kb = ipad.rect("composer-box");
    assert!(
        ipad_comp_kb[1] + ipad_comp_kb[3] <= 768.0 - KB + 0.5,
        "iPad composer must sit above keyboard: {ipad_comp_kb:?}"
    );
    ipad.rt.set_keyboard_inset(0.0);
    ipad.settle();

    ipad.rt.update(|s, _| s.set_status_bar_visible(false));
    ipad.settle();
    let rail = ipad.rect("rail");
    assert!(
        (rail[1] + rail[3] - 748.0).abs() < 0.5,
        "rail clears bottom inset when bar hidden: {rail:?}"
    );
}

#[test]
fn overview_page_on_phone_shrinks_for_keyboard() {
    let mut h = Harness::new("pi_overview_kb", PHONE);
    h.rt.set_safe_area(IPHONE_SAFE);
    h.tap("menu");
    h.tap("bot-b1");
    h.serve();
    h.tap("overview-toggle");
    h.rt.set_keyboard_inset(KB);
    h.settle();

    let scroll = h.rect("overview-scroll");
    assert!(
        scroll[1] + scroll[3] <= PHONE.1 - KB + 0.5,
        "overview-scroll must shrink above keyboard (<= 544): {scroll:?}"
    );
}

#[test]
fn context_editor_clears_keyboard_on_phone() {
    let mut h = open_chat("pi_ctx_kb", IPHONE_SAFE);
    // The context dialog has its own worker: answer it from a fixture of its own.
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("pi_ctx_kb_context");
    std::fs::create_dir_all(&dir).unwrap();
    let context = serde_json::json!({
        "enabled": true, "bot_id": "b1", "items": [],
        "pending_messages": 0, "updating": false
    });
    std::fs::write(dir.join("context_b1.json"), context.to_string()).unwrap();
    let source = Source::Fixtures(dir);
    let (tx, commands) = std::sync::mpsc::channel();
    h.rt.state.overview.connect_context(tx);
    h.rt.update(|s, _| s.open_bot_context("b1"));
    while let Ok(stamped) = commands.try_recv() {
        let reply = context::execute(&source, stamped.command);
        h.rt.update(|s, _| s.apply_context_reply(stamped.generation, reply));
    }
    h.settle();
    h.tap("ctx-add-item");
    h.settle();
    assert!(h.shows("ctx-editor"));
    h.rt.set_keyboard_inset(KB);
    h.settle();
    // The dialog ends above the keyboard; the editor scrolls inside it, its text field in view.
    let dialog = h.rect("bot-context-dialog");
    assert!(
        dialog[1] >= IPHONE_SAFE[0] - 0.5 && dialog[1] + dialog[3] <= PHONE.1 - KB + 0.5,
        "bot context dialog must sit between safe area and keyboard: {dialog:?}"
    );
    let field = h.rect("ctx-editor-text");
    assert!(
        field[1] + field[3] <= dialog[1] + dialog[3] + 0.5,
        "editor text field must be visible: {field:?} in {dialog:?}"
    );
}
