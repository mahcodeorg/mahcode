//! The held message and the races around it (`useModelSwitch.test.tsx` and more).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::model::composer_attachments::StoredUpload;
use mahcode_app::model::outbox::SendState;
use mahcode_app::model::store::Saved;
use mahcode_app::model::types::SwitchPreview;
use mahcode_app::model::uploads::{UploadCommand, UploadEvent};
use mahcode_app::model::wire::Event;
use mahcode_app::ui::{Reply, Request, State};

use super::support::*;

/// Attaches a file to the open chat and sends it, up to the check being asked.
fn send_with_file(state: &mut State, name: &str) -> (String, mpsc::Receiver<UploadCommand>) {
    let (upload, uploads) = mpsc::channel();
    state.connect_uploads(upload);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("seeds.txt");
    std::fs::write(&file, "seeds").unwrap();
    state.attach_paths(&[file]);
    let id = state.attachments_of("s1")[0].id.clone();
    state.draft = rune::TextEdit::new(TEXT);
    state.send();
    (id, uploads)
}

fn uploaded(state: &mut State, attachment_id: String) {
    state.apply_upload(UploadEvent::Done {
        session_id: "s1".into(),
        attachment_id,
        stored: StoredUpload {
            session_id: "s1".into(),
            name: "seeds.txt".into(),
            lines: vec!["[file: seeds.txt]".into()],
        },
    });
}

#[test]
fn cancel_gives_back_the_text_and_the_file_as_they_were() {
    let (mut state, requests, sent) = state();
    let (file, _uploads) = send_with_file(&mut state, "switch_files");
    uploaded(&mut state, file.clone());
    let id = asked(&requests);
    answer(&mut state, id, Ok(question()));
    assert!(state.attachments_of("s1").is_empty());
    assert_eq!(state.pending_attachments_count(), 1, "still the person's");
    state.cancel_switch();
    assert_eq!(state.draft.text, TEXT);
    assert_eq!(state.attachments_of("s1")[0].id, file);
    assert!(state.outbox.items.is_empty());
    assert_eq!(messages_sent(&sent), 0);
}

#[test]
fn a_file_that_finishes_after_the_chat_was_left_goes_back_to_that_chat() {
    let (mut state, requests, sent) = state();
    let (file, _uploads) = send_with_file(&mut state, "switch_files_late");
    state.select("b2");
    uploaded(&mut state, file);
    let id = asked(&requests);
    answer(&mut state, id, Ok(question()));
    assert!(state.chats.values().all(|c| c.switch.is_none()));
    assert_eq!(state.attachments_of("s1").len(), 1);
    assert!(state.attachments_of("s2").is_empty());
    assert_eq!(state.draft.text, "");
    state.select("b1");
    assert_eq!(state.draft.text, TEXT);
    assert_eq!(messages_sent(&sent), 0);
}

#[test]
fn leaving_the_chat_closes_the_question_and_keeps_the_text_there() {
    for leave in [
        |s: &mut State| s.select("b2"),
        |s: &mut State| s.open_managed("m1"),
    ] {
        let (mut state, requests, sent) = state();
        send(&mut state, &requests, question());
        leave(&mut state);
        assert!(state.chats["s1"].switch.is_none());
        assert!(state.outbox.items.is_empty());
        assert_eq!(state.draft.text, "");
        state.select("b1");
        assert_eq!(state.draft.text, TEXT);
        assert_eq!(messages_sent(&sent), 0);
    }
}

#[test]
fn a_late_preview_changes_nothing_in_another_chat() {
    for preview in [question(), SwitchPreview::default()] {
        let (mut state, requests, sent) = state();
        state.draft = rune::TextEdit::new(TEXT);
        state.send();
        let id = asked(&requests);
        state.select("b2");
        state.draft = rune::TextEdit::new("Hello");
        answer(&mut state, id, Ok(preview));
        assert!(state.chats.values().all(|c| c.switch.is_none()));
        assert_eq!(state.draft.text, "Hello");
        assert_eq!(messages_sent(&sent), 0);
        state.select("b1");
        assert_eq!(state.draft.text, TEXT);
    }
}

#[test]
fn a_late_answer_after_the_question_is_gone_sends_nothing() {
    let (mut state, requests, sent) = state();
    send(&mut state, &requests, question());
    state
        .chats
        .get_mut("s1")
        .unwrap()
        .switch
        .as_mut()
        .unwrap()
        .submitting = true;
    // Another model is picked while the choice is on its way.
    state.change_model("lantern/comet".into());
    assert_eq!(state.draft.text, TEXT);
    saved(&mut state, Ok(()));
    assert_eq!(messages_sent(&sent), 0);
    assert!(state.chats["s1"].switch.is_none());
}

#[test]
fn an_answer_for_an_earlier_question_does_not_send_the_next_message() {
    let (mut state, requests, sent) = state();
    send(&mut state, &requests, question());
    state.cancel_switch();
    state.draft = rune::TextEdit::default();
    send(&mut state, &requests, question());
    // Nobody has answered this one.
    saved(&mut state, Ok(()));
    assert_eq!(messages_sent(&sent), 0);
    assert!(state.chats["s1"].switch.is_some());
}

#[test]
fn another_model_picked_while_the_check_is_on_its_way_keeps_the_message() {
    let (mut state, requests, sent) = state();
    state.draft = rune::TextEdit::new(TEXT);
    state.send();
    let id = asked(&requests);
    state.change_model("lantern/comet".into());
    answer(&mut state, id, Ok(SwitchPreview::default()));
    assert_eq!(state.draft.text, TEXT);
    assert!(state.chats["s1"].switch.is_none());
    assert_eq!(messages_sent(&sent), 0);
}

#[test]
fn the_choice_is_saved_for_the_model_that_was_asked_about() {
    let (mut state, requests, _) = state();
    send(&mut state, &requests, question());
    // Changed by another client.
    emit(
        &mut state,
        Event::SessionModelChanged {
            session_id: "s1".into(),
            selected_model: Some("lantern/comet".into()),
        },
    );
    requests.try_iter().for_each(drop);
    state
        .chats
        .get_mut("s1")
        .unwrap()
        .switch
        .as_mut()
        .unwrap()
        .submitting = true;
    assert_eq!(state.chats["s1"].switch.as_ref().unwrap().model, MODEL);
}

#[test]
fn a_summary_started_elsewhere_closes_the_question() {
    let (mut state, requests, sent) = state();
    send(&mut state, &requests, question());
    emit(&mut state, started("s1"));
    assert!(state.chats["s1"].switch.is_none());
    assert_eq!(state.draft.text, TEXT);
    assert_eq!(messages_sent(&sent), 0);
}

#[test]
fn it_is_sent_exactly_once() {
    let (mut state, requests, sent) = state();
    state.draft = rune::TextEdit::new(TEXT);
    state.send();
    let id = asked(&requests);
    answer(&mut state, id.clone(), Err("offline".into()));
    answer(&mut state, id.clone(), Ok(question()));
    answer(&mut state, id, Ok(SwitchPreview::default()));
    saved(&mut state, Ok(()));
    assert_eq!(messages_sent(&sent), 1);
    assert!(state.chats["s1"].switch.is_none());

    let (mut state, requests, sent) = self::state_with_question();
    state
        .chats
        .get_mut("s1")
        .unwrap()
        .switch
        .as_mut()
        .unwrap()
        .submitting = true;
    saved(&mut state, Ok(()));
    saved(&mut state, Ok(()));
    assert_eq!(messages_sent(&sent), 1);
    drop(requests);
}

fn state_with_question() -> (State, mpsc::Receiver<Request>, Sent) {
    let (mut state, requests, sent) = state();
    send(&mut state, &requests, question());
    (state, requests, sent)
}

#[test]
fn a_message_into_a_running_turn_is_checked_too() {
    let (mut state, requests, sent) = state();
    emit(
        &mut state,
        Event::SessionStatusChanged {
            session_id: "s1".into(),
            status: "running".into(),
        },
    );
    requests.try_iter().for_each(drop);
    send(&mut state, &requests, question());
    assert_eq!(messages_sent(&sent), 0);
    assert_eq!(state.outbox.items[0].state, SendState::Held);
}

#[test]
fn a_restart_puts_a_held_message_back_into_the_box() {
    let (before, requests, _) = state_with_question();
    drop(requests);
    let saved = Saved {
        outbox: before.outbox.items.clone(),
        ..Saved::default()
    };
    let (send, _requests) = mpsc::channel();
    let mut after = State::new("test".into(), send);
    after.restore(saved);
    assert!(after.outbox.items.is_empty());
    after.apply(Reply::Bots(Ok(vec![bot("b1", "s1", "Gardener")])));
    after.select("b1");
    assert_eq!(after.draft.text, TEXT);
}
