//! Slash command menu tests (one test per rule).

use mahcode_app::model::composer_attachments::{
    AttachmentKind, ComposerAttachment, StoredUpload, UploadPhase,
};
use mahcode_app::model::wire::Command;
use mahcode_app::ui::ActivePage;
use rune::{Ime, Key};

use super::support::Harness;

#[test]
fn slash_menu_opens_filters_and_escape_clears() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    let before_box = h.rt.presented("composer-box").unwrap().0;
    h.type_text("/");
    assert!(h.shows("composer-menu"));
    assert!(h.shows("slash-model"));
    assert_eq!(h.rt.presented("composer-box").unwrap().0, before_box);

    h.type_text("re");
    assert!(h.shows("slash-rename"));
    assert!(h.shows("slash-refresh-models"));
    assert!(!h.shows("slash-model"));

    h.press(Key::Escape);
    assert!(!h.shows("composer-menu"));
    assert_eq!(h.rt.state.draft.text, "");
}

#[test]
fn slash_enter_with_menu_open_executes_and_never_sends() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    h.type_text("/mo");
    h.press(Key::Enter);
    assert!(h.rt.state.picker.open);
    assert!(h.commands().is_empty());
}

#[test]
fn slash_watchdog_prefills_on_tab_and_enter_and_validates_args() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    h.type_text("/wat");
    h.press(Key::Tab);
    assert_eq!(h.rt.state.draft.text, "/watchdog");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/watchdog ");
    assert!(h.commands().is_empty());

    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/watchdog ");
    assert!(
        h.rt
            .state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Usage: /watchdog on|off")
    );

    h.type_text("on");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "");
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::SetWatchdogEnabled { session_id, enabled: true } if session_id == "s1"
    )));
}

#[test]
fn slash_delete_asks_first_and_sends_no_request_before_confirm() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();
    let reqs_before = h.server.recorded().len();

    h.type_text("/delete");
    h.press(Key::Enter);
    assert!(h.shows("delete-session-dialog"));
    let reqs_after = h.server.recorded();
    assert_eq!(reqs_after.len(), reqs_before);
    assert!(!reqs_after.iter().any(|r| r.starts_with("DELETE ")));
}

#[test]
fn slash_compact_refuses_when_running_or_compacting_and_keeps_text() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    // While running: refuses and keeps text
    h.rt.update(|s, _| s.bots[0].status = "running".to_owned());
    h.type_text("/compact");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/compact");
    assert!(
        h.rt
            .state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("after generation finishes")
    );
    assert!(h.commands().is_empty());

    // While compacting: refuses and keeps text
    h.rt.update(|s, _| {
        s.bots[0].status = "idle".to_owned();
        s.bots[0].compacting = true;
    });
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/compact");
    assert!(
        h.rt
            .state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("once the compaction finishes")
    );
    assert!(h.commands().is_empty());

    // When idle: dispatches Compact
    h.rt.update(|s, _| s.bots[0].compacting = false);
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "");
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::Compact { session_id, .. } if session_id == "s1"
    )));
}

#[test]
fn slash_rename_new_refresh_unknown_and_paths() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    h.type_text("/refresh-models");
    h.press(Key::Enter);
    h.serve();
    assert!(
        h.server
            .recorded()
            .iter()
            .any(|r| r == "POST /api/models/refresh")
    );
    assert!(
        h.rt
            .state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Model providers refreshed")
    );

    h.type_text("/rename");
    h.press(Key::Enter);
    assert!(h.shows("rename-session-dialog"));
    h.rt.update(|s, tx| s.close_session_dialog(tx, false));
    h.settle();

    h.type_text("/new");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.active_page, ActivePage::NewSession);
    h.rt.update(|s, _| s.close_draft());
    h.settle();

    let cmds_before = h.commands().len();
    h.type_text("/frobnicate");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/frobnicate");
    assert_eq!(h.commands().len(), cmds_before);
    assert!(
        h.rt
            .state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Unknown command")
    );

    h.rt.update(|s, _| s.draft.clear());
    h.type_text("/Users/me/file.rs");
    h.press(Key::Enter);
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::SendMessage { content, .. } if content == "/Users/me/file.rs"
    )));
}

#[test]
fn attachments_with_slash_new_text_send_as_message_like_web() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();
    h.rt.update(|s, _| {
        s.attachments
            .entry("s1".to_owned())
            .or_default()
            .items
            .push(ComposerAttachment {
                id: "att1".to_owned(),
                name: "note.txt".to_owned(),
                size: 4,
                kind: AttachmentKind::File {
                    path: None,
                    bytes: Some(std::sync::Arc::from(&b"test"[..])),
                    mime: "text/plain".to_owned(),
                },
                phase: UploadPhase::Done,
                progress: 1.0,
                stored: Some(StoredUpload {
                    session_id: "s1".to_owned(),
                    name: "note.txt".to_owned(),
                    lines: vec!["[file: note.txt]".to_owned()],
                }),
                upload_id: Some("up1".to_owned()),
            });
    });
    h.type_text("/new");
    h.press(Key::Enter);
    // With attachments present, `/new` is sent as a message rather than opening a draft page.
    assert_ne!(h.rt.state.active_page, ActivePage::NewSession);
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::SendMessage { content, .. } if content.contains("/new")
    )));
}

#[test]
fn send_on_enter_off_chooses_when_menu_open_and_inserts_newline_when_closed() {
    let mut h = Harness::new(1200.0, 900.0);
    h.rt.update(|s, _| s.app_prefs.send_on_enter = false);
    h.focus_draft();

    // Menu open: Enter chooses `/model` (opens picker) and never sends or inserts newline
    h.type_text("/mo");
    h.press(Key::Enter);
    assert!(h.rt.state.picker.open);
    assert!(h.commands().is_empty());
    h.rt.update(|s, _| s.picker.open = false);
    h.settle();

    // Menu closed: Enter inserts newline and does not send
    h.type_text("hello");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "hello\n");
    assert!(h.commands().is_empty());
}

#[test]
fn click_outside_dismisses_without_clearing_and_pointer_move_selects() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    // Resting pointer over `/rename` before `/` opens must NOT change selection from `/model`
    h.type_text("/");
    let rename_rect = h.rt.presented("slash-rename").unwrap().0;
    h.press(Key::Escape);
    h.rt.pointer_move(rename_rect[0] + 10.0, rename_rect[1] + 10.0);
    h.settle();
    h.type_text("/");
    // Resting pointer did not move after opening, so Enter still runs `/model` (index 0)
    h.press(Key::Enter);
    assert!(h.rt.state.picker.open);
    h.rt.update(|s, _| s.picker.open = false);
    h.settle();

    // Real pointer movement over `/new` moves selection and Enter runs `/new`
    h.type_text("/");
    let new_rect = h.rt.presented("slash-new").unwrap().0;
    h.rt.pointer_move(new_rect[0] + 12.0, new_rect[1] + 12.0);
    h.settle();
    h.press(Key::Enter);
    assert_eq!(h.rt.state.active_page, ActivePage::NewSession);
    h.rt.update(|s, _| s.close_draft());
    h.settle();

    // Click outside dismisses `/` without clearing text, and typing `/re` stays dismissed
    h.focus_draft();
    h.type_text("/");
    assert!(h.shows("composer-menu"));
    h.rt.pointer_move(20.0, 20.0);
    h.rt.pointer_down(20.0, 20.0);
    h.rt.pointer_up(20.0, 20.0);
    h.settle();
    assert!(!h.shows("composer-menu"));
    assert_eq!(h.rt.state.draft.text, "/");

    h.focus_draft();
    h.type_text("re");
    assert!(!h.shows("composer-menu"));

    // Clearing `/` via Backspace and retyping `/` reopens
    h.press(Key::Backspace);
    h.press(Key::Backspace);
    h.press(Key::Backspace);
    h.type_text("/");
    assert!(h.shows("composer-menu"));

    // Clicking a menu item with the mouse picks it
    h.click_key("slash-model");
    assert!(h.rt.state.picker.open);
}

#[test]
fn ime_composing_keeps_enter_and_arrows() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();
    h.type_text("/");
    assert!(h.shows("composer-menu"));

    // Enter preedit composing state: Down/Enter must not select/run `/model`
    h.rt.ime(Ime::Preedit("に".to_owned(), Some((0, 3)), vec![]));
    h.settle();
    assert!(h.rt.state.draft.is_composing());
    h.press(Key::Down);
    h.press(Key::Enter);
    assert!(!h.rt.state.picker.open);
    assert!(h.commands().is_empty());
}
