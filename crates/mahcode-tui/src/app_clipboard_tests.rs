//! Unit tests for clipboard copy (`c` key) on [`App`].
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.
//!
//! The clipboard hook is injected with a stub so no real system clipboard is
//! touched during tests.

use super::app_tests::{char_key, type_text, ws_sender};
use super::{App, STATUS_HINT_TTL};
use crate::clipboard::ClipboardCopier;
use crate::TranscriptItem;

fn stub_copier() -> (
    std::sync::Arc<std::sync::Mutex<Option<String>>>,
    ClipboardCopier,
) {
    let captured: std::sync::Arc<std::sync::Mutex<Option<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let copier: ClipboardCopier =
        Box::new({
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

#[test]
fn c_key_copies_selected_message_and_shows_hint() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::User("hello world".to_string()));

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), Some("hello world".to_string()));
    assert_eq!(
        app.status_hint,
        Some("✓ Copied to clipboard".to_string())
    );
    assert_eq!(app.status_hint_ttl, super::STATUS_HINT_TTL);
}

#[test]
fn c_key_copies_explicitly_selected_message() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::User("first".to_string()));
    app.transcript.push(TranscriptItem::User("second".to_string()));
    app.transcript.selected = Some(0);

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), Some("first".to_string()));
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));
}

#[test]
fn c_key_with_no_transcript_items_is_a_no_op() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), None);
    assert_eq!(app.status_hint, None);
}

#[test]
fn c_key_copies_code_block_body_instead_of_whole_message() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::User(
        "Here is the fix:\n```rust\nfn main() {}\n```\nand that is it.".to_string(),
    ));

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), Some("fn main() {}\n".to_string()));
    assert_eq!(app.status_hint, Some("✓ Copied to clipboard".to_string()));
}

#[test]
fn c_key_copies_full_message_when_there_is_no_code_block() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::User("plain message".to_string()));

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), Some("plain message".to_string()));
}

#[test]
fn c_key_copies_assistant_message_content() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::Assistant {
        content: "Done.\n```sh\ncargo test\n```".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });

    app.handle_key_event(char_key('c'), &ws_sender());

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

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), Some("called".to_string()));
    assert_eq!(
        app.status_hint,
        Some("✗ Failed to copy to clipboard".to_string())
    );
}

#[test]
fn c_key_expires_after_status_hint_ttl_ticks() {
    let (_captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.transcript.push(TranscriptItem::User("temporary".to_string()));

    app.handle_key_event(char_key('c'), &ws_sender());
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
fn c_key_is_ignored_while_a_modal_is_active() {
    let (captured, copier) = stub_copier();
    let mut app = App::new();
    app.copy_to_clipboard = copier;
    app.active_modal = Some(crate::TuiModal::Help);
    app.transcript.push(TranscriptItem::User("x".to_string()));

    app.handle_key_event(char_key('c'), &ws_sender());

    assert_eq!(captured_text(&captured), None);
    assert_eq!(app.status_hint, None);
    assert!(matches!(app.active_modal, Some(crate::TuiModal::Help)));
}


