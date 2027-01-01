//! Combine in the sidebar toolbar: the disabled button looks disabled, keeps its place and does
//! nothing. Only the screen is read here, so the look test also runs against older sources.

use std::path::Path;

use mahcode_app::ui::State;
use rune::Runtime;

use super::pictures::{pixels, save, screen, settle};

const BUTTON: &str = "combine-selection";

/// Two idle sessions of one project, selected; `running` makes Combine unavailable.
fn toolbar_state(running: bool) -> State {
    let (mut state, _requests) = super::setup();
    state.overview.store.session_mut("soil").unwrap().private = false;
    if running {
        state.overview.store.session_mut("soil").unwrap().status = "running".into();
    }
    assert_eq!(state.combine_eligibility().is_err(), running);
    state
}

fn button(rt: &Runtime<State>) -> [f32; 4] {
    rt.presented(BUTTON).expect("the Combine button").0
}

/// The pixels inside the button on a 1200x800 screen.
fn crop(rt: &Runtime<State>) -> Vec<u8> {
    let [x, y, w, h] = button(rt).map(|v| v.round() as usize);
    let all = pixels(rt, 1200, 800);
    (y..y + h)
        .flat_map(|line| all[(line * 1200 + x) * 4..(line * 1200 + x + w) * 4].to_vec())
        .collect()
}

#[test]
fn a_disabled_combine_differs_in_colour_and_keeps_its_size() {
    for dark in [true, false] {
        let on = screen(toolbar_state(false), (1200.0, 800.0), dark);
        let off = screen(toolbar_state(true), (1200.0, 800.0), dark);
        assert_eq!(button(&on), button(&off), "dark={dark}");
        assert!(crop(&on) != crop(&off), "dark={dark}: both look the same");
    }
}

#[test]
fn a_press_on_a_disabled_combine_does_nothing() {
    let mut on = screen(toolbar_state(false), (1200.0, 800.0), true);
    on.click(BUTTON);
    settle(&mut on);
    assert!(on.presented("combine-dialog").is_some());

    let mut off = screen(toolbar_state(true), (1200.0, 800.0), true);
    off.click(BUTTON);
    settle(&mut off);
    assert!(off.presented("combine-dialog").is_none());
}

#[test]
fn disabled_button_pictures() {
    let Some(directory) = std::env::var_os("MAHCODE_COMBINE_PICTURES") else {
        return;
    };
    let directory = Path::new(&directory);
    std::fs::create_dir_all(directory).unwrap();
    for (name, width, height, dark) in [
        ("dark", 1200, 800, true),
        ("light", 1200, 800, false),
        ("phone", 390, 844, true),
        ("phone-large", 390, 844, true),
    ] {
        for surface in ["enabled", "disabled", "rename", "dialog"] {
            let mut state = toolbar_state(surface == "disabled");
            if surface == "rename" {
                // An empty name cannot be saved, so Save in this dialog is disabled.
                state.overview.store.session_mut("seed").unwrap().title = None;
                state.open_rename_session_dialog("seed");
            }
            if surface == "dialog" {
                // A session that starts to run while the dialog is open disables Confirm.
                state.open_combine_dialog();
                state.overview.store.session_mut("soil").unwrap().status = "running".into();
            }
            let mut rt = screen(state, (width as f32, height as f32), dark);
            if name == "phone-large" {
                rt.set_system_text_scale(1.4);
                settle(&mut rt);
            }
            if name.starts_with("phone") && matches!(surface, "enabled" | "disabled") {
                rt.update(|s, tx| s.open_drawer(tx));
                settle(&mut rt);
            }
            let key = match surface {
                "rename" => "rename-session-save",
                "dialog" => "combine-confirm",
                _ => BUTTON,
            };
            assert!(rt.presented(key).is_some(), "{name} {surface} needs {key}");
            let file = directory.join(format!("button-{surface}-{name}.png"));
            save(&rt, width, height, &file);
        }
    }
}
