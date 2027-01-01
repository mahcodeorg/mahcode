//! The buttons of an open context item while a save runs: they do nothing and leave the item as it
//! is. And the pictures of the panel with disabled buttons.

use std::path::Path;

use super::{Harness, WIDE};
use crate::combine_sessions::pictures::save;

const PHONE_390: (f32, f32) = (390.0, 844.0);
const BUTTONS: [&str; 4] = [
    "ctx-edit-b1-i1",
    "ctx-pin-b1-i1",
    "ctx-status-b1-i1",
    "ctx-del-b1-i1",
];

/// The bot's context with its first item open.
fn open_item(name: &str, size: (f32, f32), dark: bool) -> Harness {
    let mut h = Harness::new(name, size, dark, true);
    h.open_bot("b1");
    h.rt.update(|s, _| s.open_bot_context("b1"));
    h.settle(20);
    h.serve_context();
    h.rt.click("ctx-item-b1-i1");
    // The card slides open: wait until it has come to rest.
    h.settle(90);
    h
}

fn set_saving(h: &mut Harness, saving: bool) {
    h.rt.update(|s, _| {
        let ses = s.overview.context_session.as_mut().unwrap();
        ses.saving = saving;
    });
    h.settle(8);
}

#[test]
fn a_press_on_a_disabled_item_button_does_nothing() {
    let mut h = open_item("ctx-disabled-press", WIDE, true);
    let enabled = BUTTONS.map(|key| h.rt.presented(key).expect(key).0);
    h.settle(30);
    let later = BUTTONS.map(|key| h.rt.presented(key).expect(key).0);
    assert_eq!(later, enabled, "the item is at rest before the save starts");

    set_saving(&mut h, true);
    for (key, rect) in BUTTONS.into_iter().zip(enabled) {
        assert_eq!(h.rt.presented(key).expect(key).0, rect, "{key} moved");
        h.rt.click(key);
        h.settle(8);
        let ses = h.rt.state.overview.context_session.as_ref().unwrap();
        assert!(
            ses.draft.is_none() && ses.confirming_delete.is_none(),
            "{key}"
        );
        assert!(h.ctx_rx.try_recv().is_err(), "{key} sent a command");
        assert!(h.rt.presented(key).is_some(), "{key} closed the item");
    }

    set_saving(&mut h, false);
    h.rt.click("ctx-pin-b1-i1");
    h.settle(8);
    assert!(h.ctx_rx.try_recv().is_ok(), "an enabled Pin still works");
}

#[test]
fn disabled_context_pictures() {
    let Some(directory) = std::env::var_os("MAHCODE_COMBINE_PICTURES") else {
        return;
    };
    let directory = Path::new(&directory);
    std::fs::create_dir_all(directory).unwrap();
    for (name, size, dark) in [
        ("dark", WIDE, true),
        ("light", WIDE, false),
        ("phone", PHONE_390, true),
    ] {
        let mut h = open_item(&format!("ctx-disabled-{name}"), size, dark);
        set_saving(&mut h, true);
        // "Update now" in the header too.
        h.rt.update(|s, _| s.overview.context_session.as_mut().unwrap().starting = true);
        h.settle(8);
        for key in BUTTONS {
            assert!(h.rt.presented(key).is_some(), "{name} needs {key}");
        }
        let file = directory.join(format!("context-disabled-{name}.png"));
        save(&h.rt, size.0 as u32, size.1 as u32, &file);
    }
}
