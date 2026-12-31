//! The message box's toolbar on a phone: everything stays inside the box.

use super::*;

const MORE: &str = "composer-more";
const LONG_BRANCH: &str = "mahcode/a-long-feature-branch-for-the-greenhouse";

fn server() -> FixtureServer {
    FixtureServer::start(json!({
        "id": "sess-1",
        "permission_mode": null,
        "effective_permission_mode": "full-access",
        "permission_modes": ["ask", "accept-edits", "full-access"],
    }))
}

fn open(srv: &FixtureServer, width: f32, font: FontSizePref, branch: &str) -> Harness {
    let mut h = Harness::new(srv, (width, 844.0), true);
    h.rt.update(|s, _| {
        s.app_prefs.font_size = font;
        s.models[0].id = "opencode-go/deepseek-v4.1-flash".into();
        s.models[0].name = "DeepSeek V4.1Flash 1214".into();
        s.choices = s.models.clone();
        s.bots[0].selected_model = Some("opencode-go/deepseek-v4.1-flash#high".into());
        s.chats.get_mut("sess-1").unwrap().git = Some(git(branch));
    });
    h.rt.frame(1.0 / 60.0);
    h
}

/// Left and right edge of a control.
fn span(h: &Harness, key: &str) -> (f32, f32) {
    let ([x, _, w, _], _) =
        h.rt.presented(key)
            .unwrap_or_else(|| panic!("no {key} on screen"));
    (x, x + w)
}

/// Each control, and what is drawn in it, ends before the next one starts.
fn assert_fits(h: &Harness, keys: &[&str], case: &str) {
    let (left, right) = span(h, "composer-box");
    let mut end = left;
    for key in keys {
        let (from, to) = span(h, key);
        assert!(
            from >= end - 0.5,
            "{case}: {key} starts at {from}, before {end}"
        );
        assert!(to <= right, "{case}: {key} ends at {to}, outside {right}");
        end = to;
    }
    for (inner, outer) in [
        ("model-name", "model"),
        ("model-effort", "model"),
        ("model-chevron", "model"),
    ] {
        let ((a, b), (from, to)) = (span(h, inner), span(h, outer));
        assert!(
            a >= from && b <= to + 0.5,
            "{case}: {inner} {a}..{b} leaves {outer} {from}..{to}"
        );
    }
    let (a, b) = span(h, "model-name");
    assert!(b - a >= 30.0, "{case}: only {} left for the name", b - a);
}

#[test]
fn a_phones_toolbar_stays_inside_the_box() {
    let srv = server();
    for width in [320.0, 360.0, 390.0, 412.0] {
        for font in [FontSizePref::Default, FontSizePref::Large] {
            for branch in ["main", LONG_BRANCH] {
                let h = open(&srv, width, font, branch);
                assert_fits(
                    &h,
                    &["attach", "model", MORE, "send"],
                    &format!("{width} {font:?} {branch}"),
                );
                assert!(
                    h.rt.presented(PERMISSION_BTN).is_none(),
                    "the permission picker is in Bot Settings, not the composer"
                );
                assert!(
                    h.rt.presented("branch").is_none(),
                    "the branch is in the menu"
                );
            }
        }
    }
}

#[test]
fn a_wide_toolbar_shows_the_branch_and_the_effort() {
    let srv = server();
    let effort = |branch: &str| {
        let h = open(&srv, 1200.0, FontSizePref::Default, branch);
        assert_fits(&h, &["attach", "model", "branch", "send"], branch);
        assert!(h.rt.presented(MORE).is_none());
        let (a, b) = span(&h, "model-effort");
        b - a
    };
    let whole = effort("main");
    assert!(whole > 30.0, "the effort is cut to {whole}");
    // A long branch is cut itself, not the effort.
    let beside_long = effort(&LONG_BRANCH.repeat(3));
    assert!(
        (beside_long - whole).abs() < 0.1,
        "{beside_long} instead of {whole}"
    );
}

#[test]
fn more_options_names_the_branch_and_opens_the_list() {
    let srv = server();
    let mut h = open(&srv, 390.0, FontSizePref::Default, LONG_BRANCH);
    h.rt.click(MORE);
    h.rt.frame(1.0 / 60.0);
    let tree = a11y(&h.rt);
    let row = find_el(&tree, "composer-more-branch").expect("branch row");
    assert_eq!(row.get("name").and_then(Value::as_str), Some(LONG_BRANCH));
    assert!(
        h.rt.state.overlay_open(),
        "the drawer must not follow a swipe"
    );

    h.rt.click("composer-more-branch");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.composer_more.is_none());
    assert!(find_el(&a11y(&h.rt), "composer-more-menu").is_none());
    assert!(h.rt.presented("branch-list").is_some(), "the list opens");
    h.rt.update(|s, _| s.close_branches());
    h.rt.frame(1.0 / 60.0);

    // Another chat never shows this one's menu.
    h.rt.click(MORE);
    h.rt.frame(1.0 / 60.0);
    h.rt.update(|s, _| s.open_draft_in_project("p1"));
    h.rt.frame(1.0 / 60.0);
    assert!(find_el(&a11y(&h.rt), "composer-more-menu").is_none());
}
