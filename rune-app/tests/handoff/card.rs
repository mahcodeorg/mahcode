//! The progress card (`SummaryProgressCard.test.tsx`) and the chat's lock.

use mahcode_app::model::handoff::StreamEvent;
use mahcode_app::ui::handoff::card::view_of;
use mahcode_app::ui::kit::CondenseStage;

use super::support::*;

fn delta(text: &str) -> StreamEvent {
    StreamEvent::Delta { delta: text.into() }
}

#[test]
fn the_stages_follow_the_stream() {
    let mut desk = desk();
    let seq = start(&mut desk, false);
    let view = |desk: &Desk| view_of(&desk.state, "s1").unwrap();
    let got = view(&desk);
    assert_eq!(got.headline, "Handing off to a new session");
    assert_eq!(got.stage_label, "Reading the conversation");
    assert_eq!(got.steps, ["Read", "Write", "Create"]);
    assert_eq!(got.active, Some(0));
    assert_eq!(got.detail, format!("Summarizing with {NATIVE}"));

    stream(&mut desk.state, seq, StreamEvent::Queued { waiting: true });
    let got = view(&desk);
    assert_eq!(
        (got.stage, got.active, got.warn),
        (CondenseStage::Waiting, None, true)
    );
    assert_eq!(got.stage_label, "Not started yet");
    assert_eq!(got.detail, "Waiting for a free slot");

    stream(&mut desk.state, seq, StreamEvent::Queued { waiting: false });
    stream(
        &mut desk.state,
        seq,
        StreamEvent::Thinking { delta: "hm".into() },
    );
    assert_eq!(view(&desk).stage_label, "Thinking it through");

    stream(
        &mut desk.state,
        seq,
        StreamEvent::Retry {
            attempt: 2,
            max_retries: 5,
            retry_in_seconds: 8,
            error: "overloaded".into(),
            discard: true,
        },
    );
    let got = view(&desk);
    assert_eq!(got.detail, "Retrying 2 of 5 in 8s");
    assert!(got.warn);

    stream(&mut desk.state, seq, delta(&"word ".repeat(44)));
    let got = view(&desk);
    assert_eq!(
        (got.stage_label, got.active),
        ("Writing the summary", Some(1))
    );
    assert_eq!(got.detail, "About 40 words written");
    assert!(!got.detail.contains('%'));

    stream(
        &mut desk.state,
        seq,
        StreamEvent::Status {
            stage: "creating_session".into(),
            model: None,
        },
    );
    let got = view(&desk);
    assert_eq!(
        (got.stage_label, got.active),
        ("Creating the new session", Some(2))
    );
}

#[test]
fn an_override_says_it_replaces() {
    let mut desk = desk();
    let seq = start(&mut desk, true);
    stream(
        &mut desk.state,
        seq,
        StreamEvent::Status {
            stage: "replacing_session".into(),
            model: None,
        },
    );
    let got = view_of(&desk.state, "s1").unwrap();
    assert_eq!(
        got.headline,
        "Replacing this session with a handoff summary"
    );
    assert_eq!(got.stage_label, "Replacing the current session");
    assert_eq!(got.steps, ["Read", "Write", "Replace"]);
}

#[test]
fn a_run_of_another_window_has_no_last_step_and_reads_the_live_events() {
    let mut desk = desk();
    emit(&mut desk.state, elsewhere("s1", false));
    emit(
        &mut desk.state,
        mahcode_app::model::wire::Event::UtilityQueued {
            session_id: "s1".into(),
            waiting: true,
        },
    );
    let got = view_of(&desk.state, "s1").unwrap();
    assert_eq!(got.steps, ["Read", "Write"]);
    assert_eq!(got.detail, "Waiting for a free slot");
}

#[test]
fn the_card_shows_locks_the_chat_and_offers_no_cancel() {
    for size in [(1200.0, 800.0), (390.0, 844.0)] {
        let mut screen = Screen::new(size);
        screen.update(|s| s.draft = rune::TextEdit::new("kept"));
        screen.update(|s| emit(s, elsewhere("s1", false)));
        assert!(screen.shows("handoff-card"));
        assert!(!screen.shows("handoff-card-cancel"));
        let words = screen.words();
        assert!(
            words.contains("The chat is locked until the handoff finishes."),
            "{words}"
        );
        assert!(words.contains("Handing off to a new session Reading the conversation"));
        screen.update(|s| s.send());
        assert_eq!(screen.rt.state.draft.text, "kept");
        assert!(screen.rt.state.outbox.items.is_empty());
        assert!(!screen.rt.state.can_attach());
        screen.update(|s| {
            emit(
                s,
                mahcode_app::model::wire::Event::SessionHandoffFinished {
                    session_id: "s1".into(),
                },
            )
        });
        assert!(!screen.shows("handoff-card"));
        assert!(screen.rt.state.can_attach());
    }
}

#[test]
fn a_failure_stays_until_dismissed_and_leaves_the_draft() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.command();
    let asked = ticket(&screen.requests);
    screen.update(|s| preference(s, asked, None, None));
    screen.click("handoff-confirm");
    let seq = seq_of(screen.commands.try_recv().unwrap());
    screen.update(|s| s.draft = rune::TextEdit::new("kept"));
    screen.update(|s| {
        stream(
            s,
            seq,
            StreamEvent::Error {
                message: "provider exploded".into(),
            },
        )
    });
    assert!(screen.shows("handoff-card-error"));
    assert!(screen.words().contains("provider exploded"));
    assert!(screen.rt.state.handoff_locked("s1"));
    assert_eq!(screen.rt.state.draft.text, "kept");
    screen.click("handoff-card-dismiss");
    assert!(!screen.shows("handoff-card-error"));
    assert!(!screen.rt.state.handoff_locked("s1"));
    assert_eq!(screen.rt.state.draft.text, "kept");
}

#[test]
fn a_missing_utility_model_links_to_its_setting() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.command();
    let asked = ticket(&screen.requests);
    screen.update(|s| preference(s, asked, None, None));
    screen.click("handoff-confirm");
    let seq = seq_of(screen.commands.try_recv().unwrap());
    screen.update(|s| {
        stream(
            s,
            seq,
            StreamEvent::Error {
                message: "Choose a utility model first. The General one is not set".into(),
            },
        )
    });
    screen.click("handoff-card-settings");
    assert!(screen.rt.state.app_settings.open);
}

#[test]
fn the_bots_row_names_the_hand_off() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.update(|s| emit(s, elsewhere("s1", false)));
    let words = screen.words();
    assert!(words.contains("Handing off"), "{words}");
    assert!(!words.contains("Compacting"), "{words}");
}
