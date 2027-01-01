//! `kit::small_button_unless` and `kit::disabled_small_button` in a view of their own: size,
//! presses and keyboard focus.

use mahcode_app::ui::kit::{self, Dialog, Look, Theme, icons};
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, row};

#[derive(Default)]
struct Bench {
    /// The button cannot be used now.
    off: bool,
    /// Build it as before: `small_button(..).disabled(..)`.
    old: bool,
    pressed: u32,
    row_pressed: u32,
    closed: u32,
}

fn press(s: &mut Bench) {
    s.pressed += 1;
}

const LOOKS: [(Look, &str); 3] = [
    (Look::Quiet, "quiet"),
    (Look::Accent, "accent"),
    (Look::Danger, "danger"),
];

fn sizes(s: &Bench, cx: &mut Cx<Bench>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    let mut list = col().w_full().h_full().items_start();
    for (look, key) in LOOKS {
        let icon = Some(&icons::TRASH);
        list = list.child(kit::small_button_unless(
            s.off,
            &theme,
            key,
            icon,
            "Delete bot",
            look,
            press,
        ));
    }
    list
}

#[test]
fn a_disabled_button_has_the_size_of_an_enabled_one() {
    let mut rt = Runtime::new(Bench::default(), sizes, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let rects = |rt: &Runtime<Bench>| LOOKS.map(|(_, key)| rt.presented(key).unwrap().0);
    let enabled = rects(&rt);
    rt.update(|s, _| s.off = true);
    rt.frame(1.0 / 60.0);
    assert_eq!(rects(&rt), enabled);
}

/// A pressable row with a disabled button of each kind on it.
fn on_a_row(_: &Bench, cx: &mut Cx<Bench>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    col().w_full().h_full().child(
        row()
            .key("row")
            .w_full()
            .h(60.0)
            .center_y()
            .gap(8.0)
            .role("button")
            .label("Row")
            .on_press(|s: &mut Bench| s.row_pressed += 1)
            .child(kit::small_button_unless(
                true,
                &theme,
                "with-handler",
                None,
                "One",
                Look::Quiet,
                press,
            ))
            .child(kit::disabled_small_button(
                &theme,
                "without-handler",
                None,
                "Two",
            )),
    )
}

#[test]
fn a_press_on_a_disabled_button_does_not_reach_the_row_under_it() {
    let mut rt = Runtime::new(
        Bench::default(),
        on_a_row,
        (400.0, 100.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    for key in ["with-handler", "without-handler"] {
        rt.click(key);
        rt.frame(1.0 / 60.0);
        assert_eq!((rt.state.pressed, rt.state.row_pressed), (0, 0), "{key}");
    }
    rt.click("row");
    assert_eq!(rt.state.row_pressed, 1, "the row itself is pressable");
}

/// A dialog whose Save starts a request: it is disabled until the request ends.
fn dialog(s: &Bench, cx: &mut Cx<Bench>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    let mut root = col().w_full().h_full();
    if s.closed > 0 {
        return root;
    }
    let start = |s: &mut Bench| {
        s.pressed += 1;
        s.off = true;
    };
    let save = if s.old {
        kit::small_button(&theme, "save", None, "Save", Look::Accent, start).disabled(s.off)
    } else {
        kit::small_button_unless(s.off, &theme, "save", None, "Save", Look::Accent, start)
    };
    root = root.child(kit::dialog(
        &theme,
        Dialog {
            key: "ask",
            title: "Rename",
            subtitle: None,
            width: 400.0,
            body: col().h(40.0),
            footer: Some(row().justify_end().child(save)),
        },
        |s: &mut Bench| s.closed += 1,
    ));
    root
}

/// Where the focus is after Save is pressed, while it is disabled and once it is enabled again,
/// and what Escape does then.
fn focus_through_a_request(old: bool, escape_while_off: bool) -> (Vec<Option<String>>, u32, u32) {
    let state = Bench {
        old,
        ..Bench::default()
    };
    let mut rt = Runtime::new(state, dialog, (600.0, 400.0), Env::new(true, 1.0));
    let frames = |rt: &mut Runtime<Bench>| {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    };
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    frames(&mut rt);
    rt.click("save");
    frames(&mut rt);
    let mut focus = vec![rt.focused_key()];
    // A second press while the request runs does nothing, and does not close the dialog.
    rt.click("save");
    frames(&mut rt);
    focus.push(rt.focused_key());
    if !escape_while_off {
        rt.update(|s, _| s.off = false);
        frames(&mut rt);
        focus.push(rt.focused_key());
    }
    assert_eq!(rt.state.closed, 0);
    rt.key(escape);
    frames(&mut rt);
    (focus, rt.state.pressed, rt.state.closed)
}

#[test]
fn focus_and_escape_behave_as_with_the_disabled_flag_alone() {
    for escape_while_off in [false, true] {
        let old = focus_through_a_request(true, escape_while_off);
        let new = focus_through_a_request(false, escape_while_off);
        println!("escape_while_off={escape_while_off}: {new:?}");
        assert_eq!(new, old, "escape_while_off={escape_while_off}");
        assert_eq!((new.1, new.2), (1, 1));
    }
}
