//! Tests for input commands, pasted text, and modal filtering.

use super::app_tests::{backspace_key, char_key, enter, esc, type_text, ws_sender};
use super::{AbortState, App};
use crate::{TranscriptItem, TuiModal, TuiWsSender};

#[test]
fn slash_model_opens_model_picker() {
    let mut app = App::new();
    type_text(&mut app, "/model", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
    assert!(app.input.is_empty());
}

#[test]
fn slash_models_plural_opens_model_picker() {
    let mut app = App::new();
    type_text(&mut app, "/models", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
}

#[test]
fn slash_sessions_opens_sessions_modal() {
    let mut app = App::new();
    type_text(&mut app, "/sessions", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Sessions)));
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.active_modal, None);

}

#[test]
fn retired_overseer_command_does_not_open_a_modal() {
    let mut app = App::new();
    type_text(&mut app, "/overseer", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert_eq!(app.active_modal, None);
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::System(message)) if message.contains("Unknown command '/overseer'")
    ));
}

#[test]
fn slash_help_opens_help_modal() {
    let mut app = App::new();
    type_text(&mut app, "/help", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::Help)));
}

#[test]
fn slash_clear_empties_transcript() {
    let mut app = App::new();
    app.transcript
        .push(TranscriptItem::User("stale message".to_string()));
    assert_eq!(app.transcript.items().len(), 1);

    type_text(&mut app, "/clear", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(app.transcript.items().is_empty());
}

#[test]
fn unknown_slash_command_pushes_hint() {
    let mut app = App::new();
    type_text(&mut app, "/boggle", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert_eq!(app.transcript.items().len(), 1);
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::System(hint))
            if hint == "Unknown command '/boggle'. Type /help for available commands."
    ));
    assert!(
        !app.transcript
            .items()
            .iter()
            .any(|item| matches!(item, TranscriptItem::User(content) if content == "/boggle"))
    );
}

#[test]
fn slash_command_without_session_still_opens_modal() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();

    type_text(&mut app, "/model", &sender);
    app.handle_key_event(enter(), &sender);

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
}

#[test]
fn paste_inserts_text_into_input() {
    let mut app = App::new();
    app.handle_paste("hello, world");
    assert_eq!(app.input.buffer, "hello, world");
    assert_eq!(app.input.cursor, "hello, world".len());
}

#[test]
fn paste_activates_slash_command_suggestions() {
    let mut app = App::new();
    app.handle_paste("/model");
    assert!(app.command_suggestions.active);
    assert_eq!(app.input.buffer, "/model");
}

#[test]
fn paste_is_ignored_while_modal_is_active() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Help);
    app.handle_paste("hello");
    assert!(app.input.is_empty());
    assert!(!app.command_suggestions.active);
}

#[test]
fn modal_filter_typing_and_backspace() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);

    app.handle_key_event(char_key('g'), &sender);
    app.handle_key_event(char_key('p'), &sender);
    assert_eq!(app.modal_filter, "gp");
    assert_eq!(app.modal_selected, 0);

    app.handle_key_event(backspace_key(), &sender);
    assert_eq!(app.modal_filter, "g");
    assert_eq!(app.modal_selected, 0);

    app.handle_key_event(backspace_key(), &sender);
    assert_eq!(app.modal_filter, "");
}

#[test]
fn keys_are_consumed_by_modal_instead_of_abort_or_input() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Help);

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Idle);
    assert_eq!(app.active_modal, None);

    app.active_modal = Some(TuiModal::Help);
    app.handle_key_event(char_key('x'), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Help)));
    assert!(app.input.is_empty());
}
