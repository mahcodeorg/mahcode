//! Headless Runtime interaction tests for the diff view and card kit components.

use mahcode_app::ui::gallery::diffs::{DiffsSamples, standalone_view};
use rune::{Env, Key, KeyEvent, Mods, Runtime, Span};

fn make_rt(dark: bool, size: (f32, f32)) -> Runtime<DiffsSamples> {
    let mut rt = Runtime::new(
        DiffsSamples::new(),
        standalone_view,
        size,
        Env::new(dark, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt
}

fn press_key(rt: &mut Runtime<DiffsSamples>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn open_and_close_card_with_pointer() {
    let mut rt = make_rt(true, (960.0, 900.0));
    assert!(rt.state.closed.is_empty());

    rt.click("d-edit-head");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.closed.contains(&0));

    rt.click("d-edit-head");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.closed.contains(&0));
}

#[test]
fn open_and_close_card_with_keyboard() {
    let mut rt = make_rt(true, (960.0, 900.0));
    // First Tab focuses the first focusable header (`d-edit-head`).
    press_key(&mut rt, Key::Tab);
    press_key(&mut rt, Key::Enter);
    assert!(rt.state.closed.contains(&0));

    press_key(&mut rt, Key::Text(" ".into()));
    assert!(!rt.state.closed.contains(&0));
}

#[test]
fn show_more_expands_200_row_card() {
    let mut rt = make_rt(true, (960.0, 900.0));
    let (sx, sy) = rt.find("diffs-gallery").expect("diffs gallery scroller");
    for _ in 0..40 {
        if let Some((_, y)) = rt.find("d-200-f0-more")
            && y > 40.0
            && y < 860.0
        {
            break;
        }
        rt.wheel(sx, sy, -300.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.find("d-200-f0-more").is_some(),
        "show more button should be found"
    );
    rt.click("d-200-f0-more");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.show_all.contains(&(9, 0)));
    assert!(rt.find("d-200-f0-more").is_none());
}

#[test]
fn raw_toggle_shows_and_hides_json_args() {
    let mut rt = make_rt(true, (960.0, 900.0));
    rt.click("d-edit-raw");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.raw_open.contains(&0));

    rt.click("d-edit-raw");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.raw_open.contains(&0));
}

#[test]
fn sideways_scroll_keeps_gutter_fixed_and_vertical_wheel_passes_through() {
    let mut rt = make_rt(true, (700.0, 900.0));
    let (sx, sy) = rt.find("diffs-gallery").expect("diffs gallery scroller");
    for _ in 0..30 {
        if let Some((_, y)) = rt.find("d-long-f0-xscroll")
            && y > 60.0
            && y < 780.0
        {
            break;
        }
        rt.wheel(sx, sy, -220.0);
        rt.frame(1.0 / 60.0);
    }
    let (gx_before, gy_before) = rt
        .find("d-long-f0-scroll-area")
        .expect("long card scroll area");
    let (xx, xy) = rt.find("d-long-f0-xscroll").expect("long card xscroll");

    // Horizontal wheel moves code sideways without moving the gutter horizontally.
    rt.wheel_xy(xx, xy, -120.0, 0.0);
    rt.frame(1.0 / 60.0);
    let (gx_after, gy_after) = rt
        .find("d-long-f0-scroll-area")
        .expect("long card scroll area after xscroll");
    assert_eq!(gx_before, gx_after, "gutter x position must stay fixed");
    assert_eq!(
        gy_before, gy_after,
        "horizontal wheel must not scroll vertically"
    );

    // Vertical wheel over the code area passes through to the outer vertical scroller.
    let before_y = rt.find("d-long-f0-scroll-area").unwrap().1;
    rt.wheel_xy(xx, xy, 0.0, -180.0);
    rt.frame(1.0 / 60.0);
    let after_y = rt.find("d-long-f0-scroll-area").unwrap().1;
    assert!(
        after_y < before_y,
        "vertical wheel over xscroll should scroll outer list (before={before_y}, after={after_y})"
    );
}

#[test]
fn marked_words_do_not_affect_shaping() {
    let bg = rune::Color::srgb_u8(74, 222, 128).alpha(0.24);
    let marked = Span::new(2, 5).bg(bg, 0.0);
    let colored = Span::new(0, 10).color(rune::Color::srgb_u8(0xd1, 0x9b, 0xf7));
    assert!(
        !marked.affects_shaping(),
        "word-mark background must not shift text"
    );
    assert!(
        !colored.affects_shaping(),
        "syntax colour must not shift text"
    );
}

#[test]
fn narrow_360px_layout_builds_without_panicking() {
    let mut rt = make_rt(true, (360.0, 740.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("d-edit-head").is_some());
}
