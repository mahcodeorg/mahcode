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

    // Small drag (35px < threshold): follows finger while held, then snaps back.
    h.swipe_hold((gx, gy), (gx, gy + 35.0), 6, 0.3, true);
    assert!(h.state(|s| s.overview.sheet.is_dragging()));
    let dragged_y = h.rect("overview-sheet")[1];
    assert!(
        (dragged_y - (rest_y + 35.0)).abs() < 4.0,
        "sheet followed finger: rest={rest_y} dragged={dragged_y}"
    );
    h.lift((gx, gy + 35.0));
    h.settle();
    assert!(h.state(|s| s.overview.sheet.is_open()), "small drag snaps back");
    let after_snap = h.rect("overview-sheet")[1];
    assert!((after_snap - rest_y).abs() < 2.0, "returned to rest");

    // Slow drag past threshold (160px >= 140px): closes.
    h.swipe((gx, gy), (gx, gy + 160.0), 10, 0.8);
    h.settle();
    assert!(!h.state(|s| s.overview.sheet.is_open()), "distance drag closes");
    assert!(h.rt.find("overview-sheet").is_none());

    // Quick flick downward (60px in 0.05s => > 0.5 px/ms): closes.
    h.click("overview-toggle");
    let grab = h.rect("overview-sheet-grabber");
    let gy = grab[1] + grab[3] * 0.5;
    h.swipe((gx, gy), (gx, gy + 60.0), 4, 0.05);
    h.settle();
    assert!(!h.state(|s| s.overview.sheet.is_open()), "velocity flick closes");
    assert!(h.rt.find("overview-sheet").is_none());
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
