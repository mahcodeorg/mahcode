//! Starting, finishing, late answers, other windows and reconnects.

use mahcode_app::model::handoff::{ActiveHandoff, HandoffRecord};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::Event;
use mahcode_app::ui::{Reply, Request};

use super::support::*;

#[test]
fn a_double_press_starts_one_run() {
    let mut desk = desk();
    start(&mut desk, false);
    desk.state.confirm_handoff();
    assert!(desk.commands.try_recv().is_err());
}

#[test]
fn the_new_session_opens_when_its_chat_is_still_in_front() {
    let mut desk = desk();
    let seq = start(&mut desk, false);
    done(&mut desk.state, seq, "n1");
    assert_eq!(desk.state.chat_id().as_deref(), Some("n1"));
    assert!(desk.state.handoff.run.is_none());
}

#[test]
fn whoever_moved_to_another_chat_keeps_it() {
    let mut desk = desk();
    let seq = start(&mut desk, false);
    desk.state.select("b2");
    done(&mut desk.state, seq, "n1");
    assert_eq!(desk.state.chat_id().as_deref(), Some("s2"));
    assert!(desk.state.overview.store.session("n1").is_some());
}

#[test]
fn whoever_opened_another_tab_keeps_it() {
    let mut desk = desk();
    let seq = start(&mut desk, false);
    desk.state.open_listed("m1");
    done(&mut desk.state, seq, "n1");
    assert_eq!(desk.state.chat_id().as_deref(), Some("m1"));
}

#[test]
fn whoever_opened_a_page_or_a_dialog_keeps_it() {
    let mut desk = desk();
    let seq = start(&mut desk, false);
    desk.state.open_app_settings(None);
    done(&mut desk.state, seq, "n1");
    assert_eq!(desk.state.chat_id().as_deref(), Some("s1"));
    assert!(desk.state.app_settings.open);
}

#[test]
fn a_run_left_behind_shows_nothing_and_touches_no_newer_one() {
    let late = || mahcode_app::model::handoff::StreamEvent::Error {
        message: "late".into(),
    };
    let confirm = |screen: &mut Screen| {
        screen.command();
        let asked = ticket(&screen.requests);
        screen.update(|s| preference(s, asked, None, None));
        screen.click("handoff-confirm");
        match screen.commands.try_recv().unwrap() {
            mahcode_app::model::actions::Command::Handoff { seq, .. } => seq,
        }
    };
    let mut screen = Screen::new((1200.0, 800.0));
    let old = confirm(&mut screen);
    screen.update(|s| s.select("b2"));
    screen.update(|s| s.select("b1"));
    screen.update(|s| stream(s, old, late()));
    assert!(screen.rt.state.handoff.run.is_none());
    let new = confirm(&mut screen);
    screen.update(|s| stream(s, old, late()));
    let run = screen.rt.state.handoff.run.as_ref().unwrap();
    assert_eq!((run.seq, &run.error), (new, &None));
}

#[test]
fn an_override_reads_the_chat_again_and_stays() {
    let mut desk = desk();
    let seq = start(&mut desk, true);
    desk.requests.try_iter().for_each(drop);
    done(&mut desk.state, seq, "s1");
    assert_eq!(desk.state.chat_id().as_deref(), Some("s1"));
    assert!(desk.requests.try_iter().any(|r| matches!(
        r,
        Request::Messages { session_id, .. } if session_id == "s1"
    )));
}

#[test]
fn compacting_refuses_the_command() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.update(|s| s.bots[0].compacting = true);
    screen.command();
    assert!(screen.rt.state.handoff.dialog.is_none());
    assert!(
        screen
            .words()
            .contains("/handoff is available once the compaction finishes.")
    );
}

fn record(model: &str) -> HandoffRecord {
    HandoffRecord {
        handoff: Some(ActiveHandoff {
            model: model.into(),
            override_current: false,
        }),
        summary_progress: None,
    }
}

fn read(desk: &mut Desk, session: &str, record: HandoffRecord) {
    desk.state.apply(Reply::HandoffRecord {
        session_id: session.into(),
        record: Ok(record),
    });
}

fn asks(desk: &Desk, session: &str) -> bool {
    desk.requests
        .try_iter()
        .any(|r| matches!(r, Request::HandoffRecord { session_id } if session_id == session))
}

#[test]
fn a_chat_opened_in_the_middle_reads_the_run_from_its_record() {
    let mut desk = desk();
    desk.state.select("b2");
    assert!(asks(&desk, "s2"));
    read(&mut desk, "s2", record(OTHER));
    assert!(desk.state.handoff_locked("s2"));
    assert!(desk.state.bots[1].handing_off);
}

#[test]
fn a_reconnect_reads_the_open_chat_and_every_known_run_again() {
    let mut desk = desk();
    emit(&mut desk.state, elsewhere("s2", false));
    desk.state.live(Incoming::Down);
    desk.state.live(Incoming::Up);
    let asked: Vec<String> = desk
        .requests
        .try_iter()
        .filter_map(|r| match r {
            Request::HandoffRecord { session_id } => Some(session_id),
            _ => None,
        })
        .collect();
    assert!(
        asked.contains(&"s1".into()) && asked.contains(&"s2".into()),
        "{asked:?}"
    );
    // It ended while the app was away.
    read(&mut desk, "s2", HandoffRecord::default());
    assert!(!desk.state.handoff_locked("s2"));
    assert!(!desk.state.bots[1].handing_off);
}

#[test]
fn an_event_is_newer_than_the_record_asked_before_it() {
    let mut desk = desk();
    desk.state.select("b2");
    emit(&mut desk.state, elsewhere("s2", false));
    emit(
        &mut desk.state,
        Event::SessionHandoffFinished {
            session_id: "s2".into(),
        },
    );
    read(&mut desk, "s2", record(OTHER));
    assert!(!desk.state.handoff_locked("s2"));
}

#[test]
fn a_listed_run_marks_its_row_and_is_checked() {
    let mut desk = desk();
    let mut worker = session("m1", "Worker");
    worker.activity = Some("handoff".into());
    listed(&mut desk.state, vec![worker]);
    assert!(desk.state.overview.store.session("m1").unwrap().handing_off);
    assert!(asks(&desk, "m1"));
    read(&mut desk, "m1", HandoffRecord::default());
    assert!(!desk.state.overview.store.session("m1").unwrap().handing_off);
}

#[test]
fn a_refreshed_list_of_bots_keeps_the_mark() {
    let mut desk = desk();
    emit(&mut desk.state, elsewhere("s2", false));
    let mut bots = desk.state.bots.clone();
    for bot in &mut bots {
        bot.handing_off = false;
    }
    desk.state.apply(Reply::Bots(Ok(bots)));
    assert!(
        desk.state
            .bots
            .iter()
            .any(|b| b.session_id == "s2" && b.handing_off)
    );
}
