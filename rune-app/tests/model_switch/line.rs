//! The quiet line while the summary is written (`reducer.migration.test.ts` and the reconnect).

use mahcode_app::model::compaction::MigrationRecord;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::{Session, listed};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::{Command, Event, WaitingMessage};
use mahcode_app::ui::{Reply, Request, State};
use serde_json::json;

use super::support::*;

fn summarizing_bot(migration_ms: i64, compacting: bool) -> mahcode_app::model::types::Bot {
    let mut b = bot("b1", "s1", "Gardener");
    b.status = "running".into();
    b.summarizing = true;
    b.compacting = compacting;
    b.summary_progress = Some(
        serde_json::from_value(json!({"migration_ms": migration_ms, "compaction_ms": 1000}))
            .unwrap(),
    );
    b
}

fn age_ms(state: &State, session: &str) -> i64 {
    let started = state.chats[session].summary_started_at_ms.expect("a clock");
    chrono::Utc::now().timestamp_millis() - started
}

#[test]
fn it_says_the_daemons_words_with_a_clock_and_cancel_and_locks_nothing() {
    let mut s = Screen::new((1200.0, 800.0));
    s.update(|state| {
        emit(
            state,
            Event::SessionStatusChanged {
                session_id: "s1".into(),
                status: "running".into(),
            },
        );
        emit(
            state,
            Event::SessionMigrationStarted {
                session_id: "s1".into(),
                headline: Some("Condensing the fern notes…".into()),
            },
        );
    });
    let words = s.words();
    for wanted in ["Condensing the fern notes…", "· 0s", "Cancel"] {
        assert!(words.contains(wanted), "{wanted:?} in {words}");
    }
    s.click("model");
    assert!(s.rt.state.picker.open, "the model can still be changed");
    s.rt.update(|state, _| state.picker.open = false);
    s.settle();
    s.click("summary-cancel");
    assert!(
        matches!(s.sent.lock().unwrap().as_slice(), [Command::Cancel { session_id }] if session_id == "s1")
    );
}

#[test]
fn waiting_and_retries_are_said_under_it() {
    let mut s = Screen::new((1200.0, 800.0));
    s.update(|state| emit(state, started("s1")));
    s.update(|state| {
        emit(
            state,
            Event::UtilityQueued {
                session_id: "s1".into(),
                waiting: true,
            },
        )
    });
    assert!(s.words().contains("Waiting for a free slot"));
    s.update(|state| {
        emit(
            state,
            Event::UtilityRetry {
                session_id: "s1".into(),
                discard_preview: false,
                attempt: 2,
                max_retries: 5,
                retry_in_seconds: 8,
                error: "overloaded".into(),
            },
        )
    });
    assert!(s.words().contains("Retrying 2 of 5 in 8s"), "{}", s.words());
}

#[test]
fn the_compaction_inside_the_switch_keeps_its_clock_until_the_switch_is_over() {
    let (mut state, _requests, _) = state();
    emit(&mut state, started("s1"));
    let at = state.chats["s1"].summary_started_at_ms.unwrap() - 40_000;
    state.chats.get_mut("s1").unwrap().summary_started_at_ms = Some(at);
    emit(
        &mut state,
        Event::CompactionStarted {
            session_id: "s1".into(),
        },
    );
    emit(
        &mut state,
        Event::CompactionCompleted {
            session_id: "s1".into(),
            summary: Some("Ferns.".into()),
            tokens_after: Some(10),
            compacted_message_count: Some(2),
        },
    );
    assert_eq!(state.chats["s1"].summary_started_at_ms, Some(at));
    assert!(state.bots[0].summarizing);
    emit(
        &mut state,
        Event::SessionMigrationFinished {
            session_id: "s1".into(),
        },
    );
    assert!(!state.bots[0].summarizing && !state.bots[0].compacting);
    assert_eq!(state.chats["s1"].summary_started_at_ms, None);
    assert_eq!(state.chats["s1"].summary_headline, None);
}

#[test]
fn after_a_reconnect_the_clock_is_the_switchs_and_the_words_are_read_again() {
    let (mut state, requests, _) = state();
    emit(&mut state, started("s1"));
    state.live(Incoming::Down);
    assert_eq!(state.chats["s1"].summary_headline, None);
    state.live(Incoming::Up);
    state.apply(Reply::Bots(Ok(vec![summarizing_bot(65_000, true)])));
    assert!((64_000..70_000).contains(&age_ms(&state, "s1")));
    requests.try_iter().for_each(drop);
    let mut s = screen_of(state, requests);
    let asked: Vec<Request> = s.requests.try_iter().collect();
    let reads = asked
        .iter()
        .filter(|r| matches!(r, Request::Migration { session_id } if session_id == "s1"))
        .count();
    assert_eq!(reads, 1, "once: {asked:?}");
    let record: MigrationRecord = serde_json::from_value(json!({
        "id": "s1",
        "migration": {"headline": "Condensing the fern notes…", "strategy": "summarize"},
        "summary_progress": {"migration_ms": 66_000, "queued": true}
    }))
    .unwrap();
    s.rt.update(|state, _| {
        state.apply(Reply::Migration {
            session_id: "s1".into(),
            record: Ok(record),
        })
    });
    assert_eq!(
        s.rt.state.chats["s1"].summary_headline.as_deref(),
        Some("Condensing the fern notes…")
    );
    assert!(s.rt.state.chats["s1"].summary_progress.queued);
}

fn screen_of(state: State, requests: std::sync::mpsc::Receiver<Request>) -> Screen {
    use mahcode_app::ui;
    use rune::{App, AppSpec, Env};
    let size = (1200.0, 800.0);
    let mut spec = AppSpec::without_init("test", size, ui::view);
    spec.poll = Some(ui::poll);
    let rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    let mut screen = Screen {
        rt,
        requests,
        sent: Default::default(),
    };
    screen.settle();
    screen
}

#[test]
fn a_record_without_a_summary_ends_the_line_and_a_late_one_changes_nothing() {
    let (mut state, _requests, _) = state();
    state.apply(Reply::Bots(Ok(vec![summarizing_bot(5_000, false)])));
    state.apply(Reply::Migration {
        session_id: "s1".into(),
        record: Ok(MigrationRecord::default()),
    });
    assert!(!state.bots[0].summarizing);
    let late: MigrationRecord =
        serde_json::from_value(json!({"migration": {"headline": "Old"}})).unwrap();
    state.apply(Reply::Migration {
        session_id: "s1".into(),
        record: Ok(late),
    });
    assert_eq!(state.chats["s1"].summary_headline, None);
}

#[test]
fn a_freshly_read_list_marks_the_sessions_the_daemon_reports_as_busy() {
    let list: Vec<Session> = serde_json::from_value(json!([
        {"id": "m1", "status": "running", "activity": "summarizing"},
        {"id": "m2", "status": "running", "activity": "compacting"},
        {"id": "m3", "status": "idle"}
    ]))
    .unwrap();
    let list = listed(list);
    assert!(list[0].summarizing && !list[0].compacting);
    assert!(list[1].compacting && !list[1].summarizing);
    assert!(!list[2].summarizing && !list[2].compacting);
    let parsed = mahcode_app::model::overview::api::parse(
        &Want::Sessions,
        r#"[{"id": "m1", "activity": "summarizing"}]"#,
    )
    .unwrap();
    assert!(matches!(parsed, Data::Sessions(list) if list[0].summarizing));
}

#[test]
fn a_phone_reads_the_bot_as_working_and_a_waiting_message_waits_for_the_summary() {
    let mut s = Screen::new((390.0, 844.0));
    s.update(|state| {
        emit(
            state,
            Event::SessionStatusChanged {
                session_id: "s1".into(),
                status: "running".into(),
            },
        );
        emit(state, started("s1"));
        emit(
            state,
            Event::CompactionStarted {
                session_id: "s1".into(),
            },
        );
        emit(
            state,
            Event::WaitingMessagesChanged {
                session_id: "s1".into(),
                messages: vec![WaitingMessage {
                    id: "w".into(),
                    content: TEXT.into(),
                    after_compaction: true,
                    ..WaitingMessage::default()
                }],
                taken: Vec::new(),
            },
        );
    });
    let words = s.words();
    assert!(words.contains("Working"), "{words}");
    assert!(!words.contains("Compacting"), "{words}");
    assert!(words.contains("Sends after the summary"), "{words}");
    let [_, _, _, height] = s.rt.presented("summary-cancel").unwrap().0;
    assert!(height >= 44.0, "a finger's size: {height}");
}
