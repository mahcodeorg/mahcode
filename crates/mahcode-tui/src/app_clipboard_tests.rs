//! Unit tests for clipboard copy (`c` key) on [`App`].
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.
//!
//! The clipboard hook is injected with a stub so no real system clipboard is
//! touched during tests.

use super::app_tests::{char_key, render_app, type_text, ws_sender};
use super::{App, STATUS_HINT_TTL};
use crate::TranscriptItem;
use crate::clipboard::{ClipboardCopier, ClipboardReader};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

fn stub_copier() -> (
    std::sync::Arc<std::sync::Mutex<Option<String>>>,
    ClipboardCopier,
) {
    let captured: std::sync::Arc<std::sync::Mutex<Option<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let copier: ClipboardCopier = Box::new({
        let captured = captured.clone();
        move |text| {
            *captured.lock().expect("lock") = Some(text.to_string());
            Ok(())
        }
    });
    (captured, copier)
}

fn captured_text(lock: &std::sync::Mutex<Option<String>>) -> Option<String> {
    lock.lock().expect("lock").clone()
}

fn super_c_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('c'), KeyModifiers::SUPER)
}

#[test]
fn super_c_copies_selected_message_and_shows_hint() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("hello world".to_string()));

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), Some("hello world".to_string()));
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));
    assert_eq!(app.status_hint_ttl, super::STATUS_HINT_TTL);
}

#[test]
fn super_c_copies_explicitly_selected_message() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("first".to_string()));
    app.transcript
        .push(TranscriptItem::User("second".to_string()));
    app.transcript.selected = Some(0);

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), Some("first".to_string()));
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));
}

#[test]
fn ctrl_shift_c_copies_selected_message() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("selected message".to_string()));

    app.handle_key_event(
        KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
        &ws_sender(),
    );

    assert_eq!(
        captured_text(&captured),
        Some("selected message".to_string())
    );
}

#[test]
fn c_key_with_empty_input_and_no_transcript_inserts_char() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(app.input.buffer, "c");
    assert_eq!(captured_text(&captured), None);
    assert_eq!(app.status_hint, None);
}

#[test]
fn super_c_copies_code_block_body_instead_of_whole_message() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::User(
        "Here is the fix:\n```rust\nfn main() {}\n```\nand that is it.".to_string(),
    ));

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), Some("fn main() {}\n".to_string()));
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));
}

#[test]
fn super_c_copies_full_message_when_there_is_no_code_block() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("plain message".to_string()));

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), Some("plain message".to_string()));
}

#[test]
fn super_c_copies_assistant_message_content() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::Assistant {
        content: "Done.\n```sh\ncargo test\n```".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), Some("cargo test\n".to_string()));
}

#[test]
fn copy_failure_shows_error_hint() {
    let (captured, _copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = Box::new({
        let captured = captured.clone();
        move |_text| {
            *captured.lock().expect("lock") = Some("called".to_string());
            Err(crate::ClipboardError::CommandNotFound("pbcopy".to_string()))
        }
    });
    app.transcript.push(TranscriptItem::User("x".to_string()));

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), Some("called".to_string()));
    assert_eq!(
        app.status_hint,
        Some("✗ Failed to copy to clipboard".to_string())
    );
}

#[test]
fn super_c_expires_after_status_hint_ttl_ticks() {
    let (_captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("temporary".to_string()));

    app.handle_key_event(super_c_key(), &ws_sender());
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));

    for _ in 0..STATUS_HINT_TTL {
        app.tick();
    }
    assert_eq!(app.status_hint, None);
}

#[test]
fn c_key_while_typing_inserts_char_instead_of_copying() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    type_text(&mut app, "hello", &ws_sender());

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(app.input.buffer, "helloc");
    assert_eq!(captured_text(&captured), None);
    assert_eq!(app.status_hint, None);
}

#[test]
fn c_key_with_empty_input_and_transcript_inserts_instead_of_copying() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("hello world".to_string()));

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(app.input.buffer, "c");
    assert_eq!(captured_text(&captured), None);
    assert_eq!(app.status_hint, None);
}

#[test]
fn c_key_is_ignored_while_a_modal_is_active() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.active_modal = Some(crate::TuiModal::Help);
    app.transcript.push(TranscriptItem::User("x".to_string()));

    app.handle_key_event(super_c_key(), &ws_sender());

    assert_eq!(captured_text(&captured), None);
    assert_eq!(app.status_hint, None);
    assert!(matches!(app.active_modal, Some(crate::TuiModal::Help)));
}

#[test]
fn ctrl_v_reads_and_inserts_clipboard_text() {
    let mut app = App::new();
    let reader: ClipboardReader = Box::new(|| Ok("clipboard text".to_string()));
    app.read_from_clipboard = reader;

    app.handle_key_event(
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
        &ws_sender(),
    );

    assert_eq!(app.input.buffer, "clipboard text");
}

#[test]
fn key_fallback_and_bracketed_paste_pair_insert_only_once() {
    let mut app = App::new();
    app.read_from_clipboard = Box::new(|| Ok("same payload".to_string()));
    app.handle_key_event(
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
        &ws_sender(),
    );
    app.handle_paste("same payload");
    assert_eq!(app.input.buffer, "same payload");

    // Consecutive explicit pastes from the same event source remain distinct.
    app.handle_key_event(
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
        &ws_sender(),
    );
    assert_eq!(app.input.buffer, "same payloadsame payload");

    let mut bracketed_first = App::new();
    bracketed_first.read_from_clipboard = Box::new(|| Ok("same payload".to_string()));
    bracketed_first.handle_paste("same payload");
    bracketed_first.handle_key_event(
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
        &ws_sender(),
    );
    assert_eq!(bracketed_first.input.buffer, "same payload");
}

#[test]
fn ctrl_v_is_ignored_in_modal_and_view_only_subagent_panel() {
    let reader: ClipboardReader = Box::new(|| Ok("clipboard text".to_string()));
    let key = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    let mut modal_app = App::new();
    modal_app.read_from_clipboard = reader;
    modal_app.active_modal = Some(crate::TuiModal::Help);
    modal_app.handle_key_event(key, &ws_sender());
    assert!(modal_app.input.is_empty());

    let mut subagent_app = App::new();
    subagent_app.read_from_clipboard = Box::new(|| Ok("clipboard text".to_string()));
    subagent_app.side_panel = crate::SidePanelMode::Subagent(0);
    subagent_app.handle_key_event(key, &ws_sender());
    assert!(subagent_app.input.is_empty());
}

#[test]
fn dragging_over_transcript_copies_visible_text_and_shows_hint() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript
        .push(TranscriptItem::User("copy me".to_string()));
    let buffer = render_app(&app, Rect::new(0, 0, 80, 24));
    let start = (0..buffer.area.height)
        .find_map(|y| {
            (0..buffer.area.width.saturating_sub(6)).find_map(|x| {
                "copy me"
                    .chars()
                    .enumerate()
                    .all(|(offset, character)| {
                        buffer[(x + offset as u16, y)].symbol() == character.to_string()
                    })
                    .then_some((x, y))
            })
        })
        .expect("rendered message contains copy me");
    let (column, row) = start;
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Drag(MouseButton::Left),
        column: column + 6,
        row,
        modifiers: KeyModifiers::NONE,
    });
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: column + 6,
        row,
        modifiers: KeyModifiers::NONE,
    });

    assert_eq!(captured_text(&captured), Some("copy me".to_string()));
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));
}

#[test]
fn cloned_app_does_not_retain_runtime_transcript_selection() {
    let mut app = App::new();
    app.transcript
        .push(TranscriptItem::User("visible".to_string()));
    let buffer = render_app(&app, Rect::new(0, 0, 80, 24));
    let (x, y) = (0..buffer.area.height)
        .find_map(|y| {
            (0..buffer.area.width).find_map(|x| {
                "visible"
                    .chars()
                    .enumerate()
                    .all(|(offset, character)| {
                        buffer[(x + offset as u16, y)].symbol() == character.to_string()
                    })
                    .then_some((x, y))
            })
        })
        .expect("rendered message contains visible");
    assert!(app.transcript.begin_selection(x, y));
    assert!(app.transcript.update_selection(x + 2, y));
    assert!(app.transcript.finish_selection(x + 2, y).is_some());

    assert_eq!(app.clone().transcript.selected_text(), None);
}
