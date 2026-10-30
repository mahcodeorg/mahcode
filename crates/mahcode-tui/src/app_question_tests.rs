//! Tests for structured questions presented in the TUI.

use super::app_tests::{char_key, enter, esc, tab, type_text, ws_sender};
use super::*;
use crate::{QuestionOption, QuestionState, TuiModal};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{MessageId, SessionId};

#[test]
fn question_modal_accepts_write_in_buffer() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Question(QuestionState::single(
        "Pick a theme",
        "Theme:",
        vec!["light".to_string(), "dark".to_string()],
    )));

    for _ in 0..2 {
        app.handle_key_event(
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
            &ws_sender(),
        );
    }

    app.handle_key_event(char_key('d'), &ws_sender());
    app.handle_key_event(char_key('a'), &ws_sender());
    app.handle_key_event(char_key('r'), &ws_sender());
    if let Some(TuiModal::Question(question)) = &app.active_modal {
        assert_eq!(question.focused, question.options.len());
        assert_eq!(question.buffer, "dar");
    } else {
        panic!("expected a question modal");
    }

    app.handle_key_event(
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        &ws_sender(),
    );
    if let Some(TuiModal::Question(question)) = &app.active_modal {
        assert_eq!(question.buffer, "da");
    }

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.active_modal, None);
}

#[test]
fn structured_question_requires_preview_then_exposes_answer_to_event_loop() {
    let mut app = App::new();
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    app.active_question_request = Some((session_id, message_id, "call-1".into()));
    app.active_modal = Some(TuiModal::Question(QuestionState::from_prompt(
        "Choose",
        "Which mode?",
        vec![QuestionOption::new("safe"), QuestionOption::new("fast")],
        false,
    )));

    // Enter in edit mode selects the focused choice without submitting it.
    app.handle_key_event(enter(), &ws_sender());
    assert!(app.pending_question_answer.is_none());
    assert!(app.active_modal.is_some());

    app.handle_key_event(tab(), &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if question.preview
    ));
    app.handle_key_event(enter(), &ws_sender());
    assert!(app.active_modal.is_none());
    assert_eq!(
        app.take_pending_question_answer(),
        Some((
            session_id,
            message_id,
            "call-1".into(),
            "Selected options:\n- safe".into()
        ))
    );
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::User(answer)) if answer == "Selected options:\n- safe"
    ));
    assert_eq!(app.take_pending_question_answer(), None);
}

#[test]
fn structured_question_escape_from_preview_returns_to_editing() {
    let mut app = App::new();
    let mut question = QuestionState::from_prompt(
        "Choose",
        "Which mode?",
        vec![QuestionOption::new("safe").recommended()],
        false,
    );
    question.preview = true;
    app.active_modal = Some(TuiModal::Question(question));

    app.handle_key_event(esc(), &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if !question.preview
    ));
    assert!(app.pending_question_answer.is_none());
}

#[test]
fn question_write_in_keeps_spaces_and_supports_editing() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Question(QuestionState::from_prompt(
        "Question",
        "Anything else?",
        vec![],
        false,
    )));

    type_text(&mut app, "need one more", &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question))
            if question.buffer == "need one more" && question.focused == question.options.len()
    ));
}

#[test]
fn question_navigation_includes_custom_answer_row_and_typing_keeps_it_focused() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Question(QuestionState::single(
        "Question",
        "Pick one",
        (1..=5).map(|n| n.to_string()).collect(),
    )));

    for _ in 0..5 {
        app.handle_key_event(
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
            &ws_sender(),
        );
    }
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if question.focused == 5
    ));

    app.handle_key_event(char_key('s'), &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question))
            if question.focused == 5 && question.buffer == "s"
    ));

    app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if question.focused == 4
    ));
}

#[test]
fn question_caret_blinks_on_app_ticks() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Question(QuestionState::single(
        "Question",
        "Pick one",
        vec!["first".into()],
    )));

    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if !question.cursor_visible
    ));
    for _ in 0..14 {
        app.tick();
    }
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if !question.cursor_visible
    ));
    app.tick();
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if question.cursor_visible
    ));
    for _ in 0..15 {
        app.tick();
    }
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref question)) if !question.cursor_visible
    ));
}
