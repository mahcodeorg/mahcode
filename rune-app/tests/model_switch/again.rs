//! Sending again while the check is on its way, or with the question open; the files of a held
//! message; and what is read again after a failure.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::model::composer_attachments::StoredUpload;
use mahcode_app::model::outbox::SendState;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Page, SwitchPreview};
use mahcode_app::model::uploads::{UploadCommand, UploadEvent};
use mahcode_app::model::wire::Command;
use mahcode_app::ui::{Reply, Request, State};

use super::support::*;

/// Sends [`TEXT`] with a file and uploads it, up to the check being asked.
fn send_with_file(state: &mut State, name: &str) -> mpsc::Receiver<UploadCommand> {
    let (upload, uploads) = mpsc::channel();
    state.connect_uploads(upload);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("seeds.txt");
    std::fs::write(&file, "seeds").unwrap();
    state.attach_paths(&[file]);
    let attachment_id = state.attachments_of("s1")[0].id.clone();
    state.draft = rune::TextEdit::new(TEXT);
    state.send();
    state.apply_upload(UploadEvent::Done {
        session_id: "s1".into(),
        attachment_id,
        stored: StoredUpload {
            session_id: "s1".into(),
            name: "seeds.txt".into(),
            lines: vec!["[file: seeds.txt]".into()],
        },
    });
    uploads
}

fn read_again(state: &mut State) {
    state.apply(Reply::Messages {
        session_id: "s1".into(),
        before: None,
        page: Ok(Page::default()),
    });
}

#[test]
fn reading_the_chat_again_keeps_the_files_of_a_held_message() {
    let (mut state, requests, _) = state();
    let _uploads = send_with_file(&mut state, "switch_reread");
    let id = asked(&requests);
    answer(&mut state, id, Ok(question()));
    read_again(&mut state);
    assert_eq!(state.pending_attachments_count(), 1);
    state.cancel_switch();
    assert_eq!(state.draft.text, TEXT);
    assert_eq!(state.attachments_of("s1").len(), 1);
}

#[test]
fn nothing_else_is_sent_while_the_check_is_on_its_way() {
    let (mut state, requests, sent) = state();
    state.draft = rune::TextEdit::new(TEXT);
    state.send();
    let id = asked(&requests);
    state.draft = rune::TextEdit::new("And the moss.");
    state.send();
    assert_eq!(state.draft.text, "And the moss.");
    assert_eq!(state.outbox.items.len(), 1);
    state.resend(&id);
    assert!(
        !requests
            .try_iter()
            .any(|r| matches!(r, Request::Preview { .. }))
    );
    answer(&mut state, id, Ok(SwitchPreview::default()));
    assert_eq!(messages_sent(&sent), 1);
    assert_eq!(state.draft.text, "And the moss.");
}

#[test]
fn a_command_waits_for_the_answer_too() {
    let mut s = Screen::new((1200.0, 800.0));
    s.update(|state| {
        state.draft = rune::TextEdit::new(TEXT);
        state.send();
        state.draft = rune::TextEdit::new("/model");
    });
    s.rt.update(|state, tx| state.send_and_follow(tx));
    assert_eq!(s.rt.state.draft.text, "/model");
    assert!(!s.rt.state.picker.open);
}

#[test]
fn sending_again_with_the_question_open_asks_about_everything() {
    for preview in [question(), SwitchPreview::default()] {
        let required = preview.required;
        let (mut state, requests, sent) = state();
        let _uploads = send_with_file(&mut state, &format!("switch_again_{required}"));
        let first = asked(&requests);
        answer(&mut state, first, Ok(question()));
        state.draft = rune::TextEdit::new("And the moss.");
        state.send();
        let second = asked(&requests);
        assert!(state.chats["s1"].switch.is_none());
        assert_eq!(state.outbox.items.len(), 1);
        answer(&mut state, second, Ok(preview));
        assert_eq!(state.pending_attachments_count(), usize::from(required));
        if required {
            assert_eq!(messages_sent(&sent), 0);
            state
                .chats
                .get_mut("s1")
                .unwrap()
                .switch
                .as_mut()
                .unwrap()
                .submitting = true;
            saved(&mut state, Ok(()));
        }
        assert_eq!(messages_sent(&sent), 1);
        let both = format!("{TEXT}\nAnd the moss.");
        assert!(
            sent.borrow().iter().any(|c| matches!(c,
                Command::SendMessage { content, .. }
                    if content.starts_with(&both) && content.contains("[file: seeds.txt]"))),
            "{:?}",
            sent.borrow()
        );
    }
}

#[test]
fn a_choice_on_its_way_is_not_overtaken() {
    let (mut state, requests, _) = state();
    send(&mut state, &requests, question());
    state
        .chats
        .get_mut("s1")
        .unwrap()
        .switch
        .as_mut()
        .unwrap()
        .submitting = true;
    state.draft = rune::TextEdit::new("And the moss.");
    state.send();
    assert_eq!(state.draft.text, "And the moss.");
    assert!(state.chats["s1"].switch.is_some());
}

#[test]
fn a_retry_with_the_question_open_loses_neither_message() {
    let (mut state, requests, sent) = state();
    state.draft = rune::TextEdit::new("Older.");
    state.send();
    let older = asked(&requests);
    state.outbox.items[0].state = SendState::Failed("no".into());
    answer(&mut state, older.clone(), Ok(SwitchPreview::default()));
    send(&mut state, &requests, question());
    state.resend(&older);
    let again = asked(&requests);
    answer(&mut state, again, Ok(question()));
    assert_eq!(state.draft.text, TEXT);
    assert_eq!(state.outbox.items.len(), 1);
    assert_eq!(state.chats["s1"].switch.as_ref().unwrap().message_id, older);
    assert_eq!(messages_sent(&sent), 0);
}

#[test]
fn a_held_message_given_up_lets_its_files_go() {
    for take_back in [false, true] {
        let (mut state, requests, _) = state();
        let _uploads = send_with_file(&mut state, &format!("switch_given_up_{take_back}"));
        let id = asked(&requests);
        state.live(Incoming::Down);
        assert_eq!(state.pending_attachments_count(), 1);
        if take_back {
            state.take_back(&id);
        } else {
            state.remove_waiting(&id);
        }
        assert_eq!(state.pending_attachments_count(), 0);
    }
}

#[test]
fn a_failed_read_of_the_summary_is_tried_again() {
    let mut s = Screen::new((1200.0, 800.0));
    let mut bots = vec![bot("b1", "s1", "Gardener")];
    bots[0].summarizing = true;
    s.update(|state| state.apply(Reply::Bots(Ok(bots))));
    let reads = |s: &Screen| {
        s.requests
            .try_iter()
            .filter(|r| matches!(r, Request::Migration { .. }))
            .count()
    };
    assert_eq!(reads(&s), 1);
    s.update(|state| {
        state.apply(Reply::Migration {
            session_id: "s1".into(),
            record: Err("offline".into()),
        })
    });
    assert_eq!(reads(&s), 0, "not at once");
    for _ in 0..8 {
        s.settle();
    }
    assert_eq!(reads(&s), 1);
}

#[test]
fn the_clock_of_a_managed_session_ticks_without_events() {
    let (mut state, _requests, _) = state();
    state.open_managed("m1");
    assert!(!state.has_running_clock());
    emit(&mut state, started("m1"));
    assert!(state.has_running_clock());
}
