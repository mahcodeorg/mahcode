//! Phone overview bottom sheet tests: grabber, dim, drag-to-dismiss (distance + velocity),
//! snap back, backdrop/Escape/toggle close, keyboard shrink, and desktop popover unchanged.

#[path = "frame_support/mod.rs"]
mod frame_support;

use frame_support::Harness;
use rune::{Key, TouchPhase};

fn open_chat(name: &str) -> Harness {
    let mut h = Harness::new(name, (390.0, 844.0));
    h.tap("menu");
    h.tap("bot-b1");
    h.serve();
    h
}

#[test]
fn sheet_closes_on_backdrop_tap_escape_and_toggle() {
    let mut h = open_chat("ps_close");
    h.click("overview-toggle");
    assert!(h.rt.find("overview-sheet").is_some());
    assert!(
        h.rt.layer_masks().is_empty(),
        "no layers when sheet is open"
    );

    // Tap the dimmed chat above the sheet.
    h.rt.touch(1, TouchPhase::Started, 195.0, 80.0, h.clock);
    h.rt.touch(1, TouchPhase::Ended, 195.0, 80.0, h.clock + 0.05);
    h.settle();
    assert!(h.rt.find("overview-sheet").is_none(), "backdrop tap closes");

    // Escape closes.
    h.click("overview-toggle");
    assert!(h.rt.find("overview-sheet").is_some());
    h.key(Key::Escape);
    assert!(h.rt.find("overview-sheet").is_none(), "Escape closes");

    // Overview toggle button closes.
    h.click("overview-toggle");
    assert!(h.rt.find("overview-sheet").is_some());
    h.click("overview-toggle");
    assert!(h.rt.find("overview-sheet").is_none(), "toggle closes");
}

#[test]
fn sheet_drag_follows_finger_snaps_back_and_closes_on_distance_or_flick() {
    let mut h = open_chat("ps_drag");
    h.click("overview-toggle");
    let grab = h.rect("overview-sheet-grabber");
    let gx = grab[0] + grab[2] * 0.5;
    let gy = grab[1] + grab[3] * 0.5;
    let rest_y = h.rect("overview-sheet")[1];

    // Small drag (35px < threshold): commits after 8px slop without an 8px jump, then follows finger.
    h.swipe_hold((gx, gy), (gx, gy + 12.0), 4, 0.1, true);
    assert!(h.state(|s| s.overview.sheet.is_dragging()));
    let at_commit = h.rect("overview-sheet")[1];
    assert!(
        (at_commit - rest_y).abs() < 4.0,
        "no 8px jump on commit: rest={rest_y} at_commit={at_commit}"
    );
    h.swipe_hold((gx, gy + 12.0), (gx, gy + 35.0), 4, 0.15, true);
    let dragged_y = h.rect("overview-sheet")[1];
    assert!(
        dragged_y > rest_y + 15.0 && dragged_y < rest_y + 35.0,
        "sheet followed finger from anchor: rest={rest_y} dragged={dragged_y}"
    );
    h.lift((gx, gy + 35.0));
    h.settle();
    assert!(
        h.state(|s| s.overview.sheet.is_open()),
        "small drag snaps back"
    );
    let after_snap = h.rect("overview-sheet")[1];
    assert!((after_snap - rest_y).abs() < 2.0, "returned to rest");

    // Slow drag past threshold (160px >= 140px): closes.
    h.swipe((gx, gy), (gx, gy + 160.0), 10, 0.8);
    h.settle();
    assert!(
        !h.state(|s| s.overview.sheet.is_open()),
        "distance drag closes"
    );
    assert!(h.rt.find("overview-sheet").is_none());

    // Quick flick downward (70px in 0.05s => > 0.5 px/ms): closes.
    h.click("overview-toggle");
    let grab = h.rect("overview-sheet-grabber");
    let gy = grab[1] + grab[3] * 0.5;
    h.swipe((gx, gy), (gx, gy + 70.0), 4, 0.05);
    h.settle();
    assert!(
        !h.state(|s| s.overview.sheet.is_open()),
        "velocity flick closes"
    );
    assert!(h.rt.find("overview-sheet").is_none());
}

#[test]
fn both_sheets_apply_bottom_safe_area_once_when_keyboard_hidden() {
    let mut h = open_chat("ps_safe_bottom");
    h.rt.set_safe_area([47.0, 0.0, 34.0, 0.0]);
    h.rt.frame(0.0);

    // Overview sheet: panel reaches 844, content clears 844 - 34 = 810 by exactly one inset.
    h.click("overview-toggle");
    let sheet = h.rect("overview-sheet");
    let ov_panel = h.rect("overview-b1");
    assert!((sheet[1] + sheet[3] - 844.0).abs() < 1.0);
    assert!(
        (ov_panel[1] + ov_panel[3] - 810.0).abs() < 1.0,
        "overview content clears 34pt bottom safe area once: {ov_panel:?}"
    );

    // With keyboard open (300pt), bottom safe area is replaced by keyboard inset (ends at 544).
    h.rt.set_keyboard_inset(300.0);
    h.rt.frame(0.016);
    let ov_kb = h.rect("overview-b1");
    assert!(
        (ov_kb[1] + ov_kb[3] - 544.0).abs() < 1.0,
        "overview content ends at 544 with keyboard: {ov_kb:?}"
    );

    // Telemetry sheet: same single bottom safe-area inset when keyboard hidden, none when shown.
    h.rt.set_keyboard_inset(0.0);
    h.rt.frame(0.016);
    h.click("overview-toggle");
    h.tap("telemetry-chip");
    let tel_sheet = h.rect("telemetry-sheet");
    let tel_panel = h.rect("telemetry-panel-s1");
    assert!((tel_sheet[1] + tel_sheet[3] - 844.0).abs() < 1.0);
    assert!(
        (tel_panel[1] + tel_panel[3] - 810.0).abs() < 1.0,
        "telemetry content clears 34pt bottom safe area once: {tel_panel:?}"
    );
    h.rt.set_keyboard_inset(300.0);
    h.rt.frame(0.016);
    let tel_kb = h.rect("telemetry-panel-s1");
    assert!(
        (tel_kb[1] + tel_kb[3] - 544.0).abs() < 1.0,
        "telemetry content ends at 544 with keyboard: {tel_kb:?}"
    );
}

#[test]
fn toggle_telemetry_does_not_stack_telemetry_sheet_over_overview_sheet() {
    let mut h = open_chat("ps_no_stack");
    h.click("overview-toggle");
    assert!(h.rt.find("overview-sheet").is_some());

    h.rt.update(|s, _| s.toggle_telemetry());
    h.settle();
    assert!(
        h.rt.find("overview-sheet").is_none(),
        "opening telemetry sheet closes overview sheet"
    );
    assert!(h.rt.find("telemetry-sheet").is_some());
}

#[test]
fn sheet_shrinks_for_keyboard_at_390x844() {
    let mut h = open_chat("ps_kb");
    h.click("overview-toggle");
    let before = h.rect("overview-sheet");
    assert!((before[1] + before[3] - 844.0).abs() < 2.0);

    h.rt.set_keyboard_inset(300.0);
    h.rt.frame(0.016);
    let after = h.rect("overview-sheet");
    let bottom = after[1] + after[3];
    assert!(
        bottom <= 544.5,
        "sheet content must end at <= 544 with 300px keyboard, got {bottom}"
    );
    assert!(after[1] >= 16.0, "sheet stays below top margin");
}

fn scroll_top(h: &Harness) -> f32 {
    // The overview content's top edge moves up as it scrolls.
    h.rect("overview-profile")[1]
}

#[test]
fn a_release_slides_to_rest_and_the_next_drag_still_follows() {
    let mut h = open_chat("ps_settle");
    h.click("overview-toggle");
    let grab = h.rect("overview-sheet-grabber");
    let (gx, gy) = (grab[0] + grab[2] * 0.5, grab[1] + grab[3] * 0.5);
    let rest = h.rect("overview-sheet")[1];

    h.swipe_hold((gx, gy), (gx, gy + 100.0), 8, 0.6, true);
    h.rt.touch(1, TouchPhase::Ended, gx, gy + 100.0, h.clock);
    h.rt.frame(1.0 / 60.0);
    h.rt.frame(0.08);
    let mid = h.rect("overview-sheet")[1];
    assert!(
        mid > rest + 2.0 && mid < rest + 98.0,
        "slides back, no jump: rest={rest} mid={mid}"
    );
    h.settle();
    assert!((h.rect("overview-sheet")[1] - rest).abs() < 1.0);

    h.swipe_hold((gx, gy), (gx, gy + 30.0), 5, 0.3, true);
    let again = h.rect("overview-sheet")[1];
    assert!(
        again > rest + 10.0 && again < rest + 30.0,
        "follows again from anchor: rest={rest} again={again}"
    );
    h.lift((gx, gy + 30.0));
}

#[test]
fn a_swipe_on_the_content_scrolls_it_first_and_closes_from_the_top() {
    let mut h = open_chat("ps_content");
    h.click("overview-toggle");
    // A tall keyboard, so the content is longer than its room.
    h.rt.set_keyboard_inset(450.0);
    h.settle();
    let sheet = h.rect("overview-sheet");
    let x = sheet[0] + sheet[2] * 0.5;
    let y = sheet[1] + 90.0;
    let top = scroll_top(&h);

    // Up: the content scrolls, the sheet stays put.
    h.swipe((x, y + 100.0), (x, y), 10, 0.6);
    h.settle();
    assert!(scroll_top(&h) < top - 20.0, "content scrolled");
    assert!((h.rect("overview-sheet")[1] - sheet[1]).abs() < 1.0);

    // Down while scrolled: scrolls back, does not close.
    h.swipe((x, y), (x, y + 60.0), 10, 0.6);
    h.settle();
    assert!(h.state(|s| s.overview.sheet.is_open()), "scroll goes first");

    // Back at the top, a pull down closes.
    h.swipe((x, y - 40.0), (x, y + 200.0), 12, 0.6);
    h.settle();
    h.swipe((x, y), (x, y + 200.0), 10, 0.6);
    h.settle();
    assert!(
        h.rt.find("overview-sheet").is_none(),
        "pull at the top closes"
    );
}

#[test]
fn a_drag_damages_only_part_of_the_window_and_the_open_sheet_asks_for_no_frames() {
    let mut h = open_chat("ps_rest");
    h.click("overview-toggle");
    h.settle();
    assert!(!h.rt.animating(), "no animation at rest");
    assert!(h.rt.wake_deadline().is_none(), "no frames at rest");
    assert!(!h.rt.has_layer_effects_in_chunks(), "no layers");

    let grab = h.rect("overview-sheet-grabber");
    let (gx, gy) = (grab[0] + grab[2] * 0.5, grab[1] + grab[3] * 0.5);
    h.swipe_hold((gx, gy), (gx, gy + 40.0), 4, 0.2, true);
    h.rt.touch(1, TouchPhase::Moved, gx, gy + 50.0, h.clock + 0.05);
    h.rt.frame(1.0 / 60.0);
    if let Some(hints) = h.rt.damage_hints() {
        assert!(hints.full_reason.is_none(), "{:?}", hints.full_reason);
    }
    h.clock += 0.05;
    h.lift((gx, gy + 50.0));
    h.settle();
    assert!(!h.rt.animating(), "settled");
    assert!(h.rt.wake_deadline().is_none(), "no frames after settling");
}

#[test]
fn a_wide_window_has_no_sheet() {
    let mut h = Harness::new("ps_wide", (1280.0, 800.0));
    h.click("bot-b1");
    h.serve();
    if !h.shows("overview-b1") {
        h.click("overview-toggle");
    }
    assert!(h.shows("overview-b1"), "the card, not a sheet");
    assert!(h.rt.find("overview-sheet").is_none());
}
