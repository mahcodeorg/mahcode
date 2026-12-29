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
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("d-200-f0-more"))
        .and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Show less"));
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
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
    rt.click("d-200-f0-more");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.show_all.contains(&(9, 0)));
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

#[test]
fn closed_cards_build_no_diff_rows_and_opening_one_builds_only_that_one() {
    use mahcode_app::model::diff::{DiffVerb, tool_diff_for};
    use mahcode_app::ui::kit::Theme;
    use mahcode_app::ui::kit::diff::{
        DiffCardData, DiffCardStatus, DiffCardView, PreparedFileDiff, diff_card,
    };
    use rune::{Cx, El, col};
    use serde_json::json;

    struct State {
        cards: Vec<DiffCardData>,
        open: Vec<bool>,
    }

    let make = |i: usize| {
        let content: String = (1..=60)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let diff = tool_diff_for(
            "write",
            &json!({ "path": format!("f{i}.txt"), "content": content }),
        )
        .unwrap();
        DiffCardData {
            key: format!("cc-{i}"),
            verb: DiffVerb::Write,
            status: DiffCardStatus::Done,
            replace_all: false,
            stats: diff.stats,
            files: diff
                .files
                .iter()
                .map(PreparedFileDiff::from_model)
                .collect(),
            hint_path: None,
            output: None,
            raw_args: Some(std::sync::Arc::from("{}")),
        }
    };

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        let theme = Theme::new(cx.env().system_dark);
        let mut c = col().w(800.0);
        for (i, card) in s.cards.iter().enumerate() {
            c = c.child(diff_card(
                &theme,
                DiffCardView {
                    data: card,
                    open: s.open[i],
                    animating: false,
                    reduced_motion: false,
                    raw_open: false,
                    show_all_files: &[false],
                    show_all_patch_files: false,
                    touch: false,
                    show_all_badge: true,
                    placeholder_rows: None,
                    hide_stats: false,
                    output_override: None,
                    own_selection_group: true,
                },
                move |st: &mut State| st.open[i] = !st.open[i],
                |_: &mut State| {},
                |_: &mut State, _, _| {},
                |_: &mut State| {},
            ));
        }
        c
    }

    let cards: Vec<_> = (0..20).map(make).collect();
    let mut rt = Runtime::new(
        State {
            cards,
            open: vec![false; 20],
        },
        view,
        (900.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    for i in 0..20 {
        assert!(
            rt.find(&format!("cc-{i}-f0")).is_none(),
            "closed card {i} built diff rows"
        );
    }

    rt.click("cc-0-head");
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("cc-0-f0").is_some(),
        "opened card 0 should build its diff"
    );
    for i in 1..20 {
        assert!(
            rt.find(&format!("cc-{i}-f0")).is_none(),
            "closed card {i} built diff rows"
        );
    }
}

#[test]
fn short_diff_renders_cleanly_at_360_700_and_1100_without_sideways_scroll() {
    for w in [360.0, 700.0, 1100.0] {
        let mut rt = make_rt(true, (w, 900.0));
        let (x, y) = rt.find("d-edit-f0-xscroll").expect("edit xscroll");
        let before_x = rt.find("d-edit-f0-scroll-area").unwrap().0;
        rt.wheel_xy(x, y, -200.0, 0.0);
        rt.frame(1.0 / 60.0);
        let after_x = rt.find("d-edit-f0-scroll-area").unwrap().0;
        assert_eq!(before_x, after_x, "width {w}: short diff must not shift");
    }
}

#[test]
fn long_line_with_cyrillic_cjk_and_emoji_is_not_truncated() {
    use mahcode_app::model::diff::tool_diff_for;
    use mahcode_app::ui::kit::diff::PreparedFileDiff;
    use serde_json::json;

    let old = "привет 世界 🚀 alpha beta gamma delta";
    let new = "привет 世界 🎉 alpha beta gamma delta 日本語 тест";
    let diff = tool_diff_for(
        "edit",
        &json!({ "path": "i18n.txt", "old_string": old, "new_string": new }),
    )
    .unwrap();
    let prep = PreparedFileDiff::from_model(&diff.files[0]);
    assert!(prep.rows.iter().any(|r| match r {
        mahcode_app::ui::kit::diff::PreparedRow::Line { display_text, .. } => display_text == new,
        _ => false,
    }));
}
