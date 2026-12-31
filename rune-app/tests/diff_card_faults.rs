//! The failed diff card (dimming, the wrapped error) and blocks that must stand still.

mod chat_support;

use chat_support::{Harness, PHONE, WIDE, agent, user};
use mahcode_app::model::app_prefs::FontSizePref;
use mahcode_app::ui::kit::Theme;
use mahcode_app::ui::kit::diff::{DIMMED_ALPHA, DiffInk, DiffPalette};
use serde_json::{Value, json};

fn edit(id: &str, path: &str, old: &str, new: &str, result: &str, failed: bool) -> Value {
    json!({"id": id, "tool_name": "edit",
           "arguments": {"path": path, "old_string": old, "new_string": new},
           "result": result, "is_error": failed})
}

fn chat(name: &str, size: (f32, f32), calls: Value) -> Harness {
    let mut h = Harness::open(
        name,
        json!([user("u1", "Change it."), agent("a1", "", None, calls)]),
        size,
    );
    h.open_turns();
    h.wait_diffs();
    h
}

fn palette_fields(p: &DiffPalette) -> [(&'static str, rune::Color); 15] {
    [
        ("add_bg", p.add_bg),
        ("add_gutter", p.add_gutter),
        ("add_word", p.add_word),
        ("add_fg", p.add_fg),
        ("del_bg", p.del_bg),
        ("del_gutter", p.del_gutter),
        ("del_word", p.del_word),
        ("del_fg", p.del_fg),
        ("hljs_keyword", p.hljs_keyword),
        ("hljs_string", p.hljs_string),
        ("hljs_number", p.hljs_number),
        ("hljs_title", p.hljs_title),
        ("hljs_attr", p.hljs_attr),
        ("hljs_meta", p.hljs_meta),
        ("hljs_comment", p.hljs_comment),
    ]
}

#[test]
fn a_failed_diff_dims_each_colour_by_its_own_alpha() {
    for dark in [true, false] {
        let theme = Theme::new(dark);
        let plain = DiffInk::new(&theme, false);
        let dim = DiffInk::new(&theme, true);
        let mut pairs = vec![
            ("panel", plain.panel, dim.panel),
            ("fg", plain.fg, dim.fg),
            ("faint", plain.faint, dim.faint),
            ("muted", plain.muted, dim.muted),
        ];
        for ((name, a), (_, b)) in palette_fields(&plain.palette)
            .into_iter()
            .zip(palette_fields(&dim.palette))
        {
            pairs.push((name, a, b));
        }
        for (name, a, b) in pairs {
            assert_eq!((a.r, a.g, a.b), (b.r, b.g, b.b), "{name} changed hue");
            assert!(
                (b.a - a.a * DIMMED_ALPHA).abs() < 1e-6,
                "{name}: {} dimmed to {}",
                a.a,
                b.a
            );
        }
    }
}

#[test]
fn a_diff_that_did_not_fail_keeps_the_colours_it_had() {
    for dark in [true, false] {
        let theme = Theme::new(dark);
        let ink = DiffInk::new(&theme, false);
        assert_eq!(ink.panel, theme.panel.alpha(1.0));
        assert_eq!(ink.fg, theme.fg.alpha(1.0));
        assert_eq!(ink.faint, theme.faint.alpha(1.0));
        assert_eq!(ink.muted, theme.muted.alpha(1.0));
        let palette = DiffPalette::for_theme(&theme);
        assert_eq!(palette_fields(&ink.palette), palette_fields(&palette));
    }
}

#[test]
fn a_long_error_wraps_inside_its_box() {
    let path = format!("/srv/garden/{}/beds.rs", "very_long_folder_name".repeat(8));
    let error = format!(
        "Could not find old_string in {path}. Make sure it matches exactly, including whitespace."
    );
    let calls = json!([edit("c1", "beds.rs", "a", "b", &error, true)]);
    for (i, size) in [PHONE, (640.0, 800.0), WIDE].into_iter().enumerate() {
        for font in [FontSizePref::Default, FontSizePref::Large] {
            let name = format!("diff_error_{i}_{font:?}");
            let mut h = chat(&name, size, calls.clone());
            h.rt.update(|s, _| s.app_prefs.font_size = font);
            h.wait(0.5);
            let at = |key: &str| h.rect(key).unwrap_or_else(|| panic!("{name}: no {key}"));
            let card = at("diff-c1");
            let frame = at("diff-c1-error");
            let text = at("diff-c1-error-text");
            let right = |r: [f32; 4]| r[0] + r[2];
            assert!(
                right(frame) <= right(card) + 0.5,
                "{name}: {frame:?} {card:?}"
            );
            assert!(
                right(text) <= right(frame) + 0.5,
                "{name}: {text:?} {frame:?}"
            );
            assert!(text[3] > 30.0, "{name}: one line only: {text:?}");
        }
    }
}

#[test]
fn blocks_stand_still_under_the_pointer_and_after_copy() {
    let code = "Here:\n\n```sh\nwater --plant basil\n```";
    for size in [WIDE, PHONE] {
        let mut h = Harness::open(
            &format!("diff_still_{}", size.0 as u32),
            json!([
                user("u1", "Water them."),
                agent(
                    "a1",
                    "",
                    None,
                    json!([edit("c1", "beds.rs", "a", "b", "ok", false)])
                ),
                agent("a2", code, None, json!([])),
            ]),
            size,
        );
        h.open_turns();
        h.wait_diffs();
        let keys = [
            "bubble-u1",
            "copy-msg-u1",
            "diff-c1",
            "diff-c1-head",
            "copy-code-a2-0",
            "copy-msg-a2",
        ];
        let rects = |h: &Harness| keys.map(|k| h.rect(k));
        let resting = rects(&h);
        for key in keys {
            h.point(key);
            assert_eq!(rects(&h), resting, "pointer on {key}");
        }
        // The button over the code has nothing beside it and fits its word, as on the web: it
        // alone may grow, to the left. Its right edge and height stay.
        let code_button = keys.iter().position(|k| *k == "copy-code-a2-0").unwrap();
        let still = |h: &Harness| {
            let mut now = rects(h);
            now[code_button] = now[code_button].map(|[x, y, w, t]| [x + w, y, 0.0, t]);
            now
        };
        let resting = still(&h);
        for key in ["copy-msg-u1", "copy-code-a2-0", "copy-msg-a2"] {
            h.click(key);
            assert_eq!(h.label(key), "Copied");
            for (i, (now, was)) in still(&h).iter().zip(&resting).enumerate() {
                let off = now
                    .zip(*was)
                    .map(|(n, w)| (0..4).any(|k| (n[k] - w[k]).abs() > 0.01));
                assert_eq!(off, Some(false), "after {key}: {} {now:?} {was:?}", keys[i]);
            }
        }
    }
}
