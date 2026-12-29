//! Headless Runtime tests for Step 2: quiet compaction activity line, unlocked composer,
//! waiting message actions, overview card, per-bot isolation, reconnect, Escape focus return,
//! and 500-message frame timing with zero transcript row rebuilds.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use mahcode_app::loader;
use mahcode_app::model::compaction::SummaryProgressStage;
use mahcode_app::model::context::StampedContextCommand;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Command, Event, ServerMessage, WaitingMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 820.0);

fn write_fixtures(name: &str, msg_count: usize) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants", "icon": "avatar:201",
            "status": "idle", "context_enabled": false, "keep_recent_turns": 4,
            "context_tokens": 12000, "auto_compact_tokens": 32000,
            "selected_model": "openai/gpt-5"
        },
        {
            "id": "b2", "session_id": "s2", "name": "Cook",
            "description": "Plans meals", "icon": "icon:coffee",
            "status": "idle", "context_enabled": false, "keep_recent_turns": 4,
            "context_tokens": 8000, "auto_compact_tokens": 32000
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();

    let mut msgs = Vec::with_capacity(msg_count);
    for i in 0..msg_count {
        let role = if i % 2 == 0 { "user" } else { "assistant" };
        msgs.push(json!({
            "id": format!("m{i}"),
            "role": role,
            "content": format!("Message {i} about the garden and watering schedule."),
            "created_at": "2026-03-01T10:00:00Z"
        }));
    }
    std::fs::write(dir.join("m_s1.json"), serde_json::to_string(&msgs).unwrap()).unwrap();
    std::fs::write(
        dir.join("m_s2.json"),
        json!([
            {"id": "m2-0", "role": "user", "content": "Plan dinner.", "created_at": "2026-03-01T10:02:00Z"}
        ])
        .to_string(),
    )
    .unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    _ctx_rx: Receiver<StampedContextCommand>,
    commands_rx: Receiver<Command>,
    source: Source,
}

impl Harness {
    fn new(name: &str, msg_count: usize, dark: bool) -> Self {
        let source = write_fixtures(name, msg_count);
        let (send, requests) = mpsc::channel();
        let (ctx_tx, ctx_rx) = mpsc::channel();
        let (cmd_tx, commands_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect_context(ctx_tx);
        state.link = Some(Box::new(move |cmd| {
            let _ = cmd_tx.send(cmd);
        }));
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let env = Env::new(dark, 1.0);
        let mut rt = App::new(AppSpec::without_init("step2", WIDE, ui::view))
            .init(move || state)
            .headless_runtime(WIDE, env);
        rt.frame(0.0);
        Self {
            rt,
            requests,
            _ctx_rx: ctx_rx,
            commands_rx,
            source,
        }
    }

    fn drain(&mut self) {
        let requests = &self.requests;
        let source = &self.source;
        self.rt
            .update(|s, _| loader::serve_pending(s, requests, source));
    }

    fn select_bot(&mut self, bot_id: &str) {
        let id = bot_id.to_owned();
        self.rt.update(move |s, _| s.select(&id));
        self.drain();
        self.rt.frame(1.0 / 60.0);
    }

    fn emit(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }

    fn tick(&mut self, secs: f64) {
        let dt = 1.0 / 60.0;
        let steps = (secs / dt).round().max(1.0) as usize;
        for _ in 0..steps {
            self.rt.frame(dt);
        }
    }
}

#[test]
fn stages_through_fake_event_stream_and_clears_on_complete() {
    let mut h = Harness::new("s2_stages", 4, true);
    h.select_bot("b1");

    // Start compaction.
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    assert!(
        h.rt.presented("working-compacting").is_none(),
        "no big card in chat for compaction"
    );
    assert!(
        h.rt.presented("activity-compaction").is_some(),
        "quiet activity line shown in transcript"
    );
    assert!(
        h.rt.presented("overview-compaction-card").is_some(),
        "overview compaction card shown"
    );
    assert!(
        h.rt.presented("overview-compaction-stage-s1-reading")
            .is_some()
    );

    // Thinking
    h.emit(Event::SessionSummaryProgress {
        session_id: "s1".into(),
        delta: "analyzing".into(),
        thinking: true,
        words: None,
    });
    assert!(
        h.rt.presented("overview-compaction-stage-s1-thinking")
            .is_some()
    );

    // Writing
    h.emit(Event::SessionSummaryProgress {
        session_id: "s1".into(),
        delta: "Summary of prior discussion".into(),
        thinking: false,
        words: Some(12),
    });
    assert!(
        h.rt.presented("overview-compaction-stage-s1-writing")
            .is_some()
    );

    // Retry
    h.emit(Event::UtilityRetry {
        session_id: "s1".into(),
        discard_preview: false,
        attempt: 1,
        max_retries: 3,
        retry_in_seconds: 5,
        error: "rate limited".into(),
    });
    assert!(h.rt.state.chats["s1"].summary_progress.retry.is_some());

    // Waiting (queued)
    h.emit(Event::UtilityQueued {
        session_id: "s1".into(),
        waiting: true,
    });
    assert!(
        h.rt.presented("overview-compaction-stage-s1-waiting")
            .is_some()
    );

    // Complete -> state clears and animations stop after slide_in closes.
    h.emit(Event::CompactionCompleted {
        session_id: "s1".into(),
        summary: Some("Condensed summary.".into()),
        tokens_after: Some(4000),
        compacted_message_count: Some(2),
    });
    h.drain();
    assert!(!h.rt.state.bots[0].compacting);
    assert!(h.rt.state.chats["s1"].summary_started_at_ms.is_none());
    h.tick(0.6);
    assert!(
        h.rt.presented("activity-compaction").is_none(),
        "activity line gone after completion"
    );
}

#[test]
fn lost_connection_clears_compaction_and_reconnect_keeps_start_time() {
    let mut h = Harness::new("s2_reconnect", 2, true);
    h.select_bot("b1");

    // Simulate an already-running compaction from 10 seconds ago.
    let earlier_ms = chrono::Utc::now().timestamp_millis() - 10_000;
    h.rt.update(move |s, _| {
        s.chats.get_mut("s1").unwrap().summary_started_at_ms = Some(earlier_ms);
    });
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    assert_eq!(
        h.rt.state.chats["s1"].summary_started_at_ms,
        Some(earlier_ms),
        "CompactionStarted must not reset existing start time"
    );

    // Disconnect clears everything.
    h.rt.update(|s, _| s.live(Incoming::Down));
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.bots[0].compacting);
    assert!(h.rt.state.chats["s1"].summary_started_at_ms.is_none());
    assert_eq!(h.rt.state.chats["s1"].summary_words, 0);
}

#[test]
fn two_bots_compacting_at_once_stay_isolated() {
    let mut h = Harness::new("s2_two_bots", 2, true);
    h.select_bot("b1");
    h.select_bot("b2");

    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    h.emit(Event::CompactionStarted {
        session_id: "s2".into(),
    });
    h.emit(Event::SessionSummaryProgress {
        session_id: "s1".into(),
        delta: "bot one".into(),
        thinking: true,
        words: None,
    });
    h.emit(Event::SessionSummaryProgress {
        session_id: "s2".into(),
        delta: "bot two summary words".into(),
        thinking: false,
        words: Some(25),
    });

    assert_eq!(
        h.rt.state.chats["s1"].summary_progress.stage(),
        SummaryProgressStage::Thinking
    );
    assert_eq!(
        h.rt.state.chats["s2"].summary_progress.stage(),
        SummaryProgressStage::Writing
    );
    assert_eq!(h.rt.state.chats["s2"].summary_progress.words, 25);

    // Completing s1 leaves s2 untouched.
    h.emit(Event::CompactionCompleted {
        session_id: "s1".into(),
        summary: Some("done".into()),
        tokens_after: Some(1000),
        compacted_message_count: Some(1),
    });
    assert!(!h.rt.state.bots[0].compacting);
    assert!(h.rt.state.bots[1].compacting);
    assert_eq!(h.rt.state.chats["s2"].summary_progress.words, 25);
}

#[test]
fn send_edit_and_remove_waiting_message_during_compaction() {
    let mut h = Harness::new("s2_waiting", 2, true);
    h.select_bot("b1");
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });

    // Inject a held waiting message (as the daemon does during compaction).
    h.emit(Event::WaitingMessagesChanged {
        session_id: "s1".into(),
        taken: vec![],
        messages: vec![WaitingMessage {
            id: "w1".into(),
            content: "Remember the basil.".into(),
            can_force: true,
            forcing: false,
            after_compaction: true,
            hold_reason: None,
        }],
    });
    assert!(
        h.rt.presented("edit-w1").is_some(),
        "Edit action shown on held message"
    );
    assert!(
        h.rt.presented("remove-w1").is_some(),
        "Remove action shown on held message"
    );
    assert!(
        h.rt.presented("force-w1").is_none(),
        "Interrupt/Send now must NOT be offered during compaction"
    );

    // Remove puts nothing in composer and sends RemoveWaiting.
    h.rt.click("remove-w1");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.chats["s1"].waiting.is_empty());
    assert!(h.rt.state.draft.text.is_empty());
    let saw_remove = h
        .commands_rx
        .try_iter()
        .any(|c| matches!(c, Command::RemoveWaiting { message_id, .. } if message_id == "w1"));
    assert!(saw_remove, "RemoveWaiting command dispatched");

    // Re-add and click Edit -> moves text into composer.
    h.emit(Event::WaitingMessagesChanged {
        session_id: "s1".into(),
        taken: vec![],
        messages: vec![WaitingMessage {
            id: "w2".into(),
            content: "Check the mint.".into(),
            can_force: false,
            forcing: false,
            after_compaction: true,
            hold_reason: None,
        }],
    });
    h.rt.click("edit-w2");
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.draft.text, "Check the mint.");
}

#[test]
fn line_card_and_button_open_dialog_and_escape_closes() {
    let mut h = Harness::new("s2_openers", 2, true);
    h.select_bot("b1");
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });

    for opener in [
        "activity-compaction",
        "overview-compaction-card",
        "compact-now",
    ] {
        h.rt.click(opener);
        h.rt.frame(1.0 / 60.0);
        assert!(
            h.rt.state.overview.compaction_live.is_some(),
            "{opener} opened live compaction dialog"
        );
        assert_eq!(
            h.rt.state.overview.compaction_opener.as_deref(),
            Some(opener)
        );
        h.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        h.rt.frame(1.0 / 60.0);
        assert!(
            h.rt.state.overview.compaction_live.is_none(),
            "Escape closed dialog opened by {opener}"
        );
    }
}

#[test]
fn scroll_stays_put_and_500_messages_rebuild_no_rows() {
    let mut h = Harness::new("s2_500", 500, true);
    h.select_bot("b1");
    h.rt.update(|s, _| {
        s.chats.get_mut("s1").unwrap().at_bottom = false;
    });
    let rev_before = h.rt.state.chats["s1"].revision;

    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });

    let mut times_ms = Vec::with_capacity(600);
    for i in 0..600 {
        if i % 60 == 0 {
            h.rt.update(move |s, _| {
                s.live(Incoming::Messages(vec![ServerMessage::Event(
                    Event::SessionSummaryProgress {
                        session_id: "s1".into(),
                        delta: "chunk ".into(),
                        thinking: false,
                        words: Some((i / 60 + 1) * 10),
                    },
                )]));
            });
        }
        let t0 = Instant::now();
        h.rt.frame(1.0 / 60.0);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    assert_eq!(
        h.rt.state.chats["s1"].revision, rev_before,
        "compaction progress must not bump transcript revision or rebuild rows"
    );
    assert!(
        !h.rt.state.chats["s1"].at_bottom,
        "scroll stays put when reader scrolled up"
    );

    times_ms.sort_by(|a, b| a.total_cmp(b));
    let mean = times_ms.iter().sum::<f64>() / times_ms.len() as f64;
    let p50 = times_ms[times_ms.len() / 2];
    let p95 = times_ms[(times_ms.len() * 95) / 100];
    println!("500-msg compaction 600 frames: mean={mean:.3}ms p50={p50:.3}ms p95={p95:.3}ms");
}
