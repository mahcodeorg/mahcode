//! Headless Runtime tests covering Step 2c fixes and missing checks (points 1-14).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::compaction::SummaryProgressStage;
use mahcode_app::model::context::StampedContextCommand;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage, WaitingMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

// The rail takes 64 of the width, so the card still has the room beside the chat.
const WIDE: (f32, f32) = (1500.0, 820.0);

fn write_fixtures(name: &str, msgs: serde_json::Value, bot_status: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener",
        "description": "Looks after plants", "icon": "avatar:201",
        "status": bot_status, "context_enabled": false, "keep_recent_turns": 4,
        "context_tokens": 12000, "auto_compact_tokens": 32000,
        "selected_model": "openai/gpt-5"
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), msgs.to_string()).unwrap();
    Source::Fixtures(dir)
}

fn simple_msgs(count: usize) -> serde_json::Value {
    let mut msgs = Vec::with_capacity(count);
    for i in 0..count {
        msgs.push(json!({
            "id": format!("m{i}"),
            "role": if i % 2 == 0 { "user" } else { "assistant" },
            "content": format!("Message {i} about watering the greenhouse."),
            "created_at": "2026-03-01T10:00:00Z"
        }));
    }
    json!(msgs)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    _ctx_rx: Receiver<StampedContextCommand>,
    source: Source,
}

impl Harness {
    fn new(name: &str, msgs: serde_json::Value, bot_status: &str) -> Self {
        let source = write_fixtures(name, msgs, bot_status);
        let (send, requests) = mpsc::channel();
        let (ctx_tx, ctx_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect_context(ctx_tx);
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("step2c", WIDE, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(WIDE, Env::new(true, 1.0));
        rt.frame(0.0);
        Self {
            rt,
            requests,
            _ctx_rx: ctx_rx,
            source,
        }
    }

    fn drain(&mut self) {
        let reqs = &self.requests;
        let src = &self.source;
        self.rt.update(|s, _| loader::serve_pending(s, reqs, src));
    }

    fn open_bot(&mut self) {
        self.rt.update(|s, _| s.select("b1"));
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

    fn a11y_text(&self) -> String {
        self.rt.a11y_json()
    }
}

#[test]
fn point1_new_turn_after_one_hour_gap_resets_last_event_at() {
    let mut h = Harness::new("s2c_p1", simple_msgs(2), "idle");
    h.open_bot();
    let hour_ago = chrono::Utc::now().timestamp_millis() - 3_600_000;
    h.rt.update(move |s, _| {
        s.chats.get_mut("s1").unwrap().last_event_at_ms = Some(hour_ago);
    });
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    let text = h.a11y_text();
    assert!(
        !text.contains("no output for 3600"),
        "new turn must reset last_event_at_ms; saw: {text}"
    );
    assert!(text.contains("Working…"));

    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "idle".into(),
    });
    assert!(h.rt.state.chats["s1"].last_event_at_ms.is_none());
    assert!(h.rt.state.chats["s1"].turn_started_at_ms.is_none());
    assert!(h.rt.state.chats["s1"].phase.is_none());
}

#[test]
fn point2_overview_card_slot_removed_after_compaction_settles() {
    let mut h = Harness::new("s2c_p2", simple_msgs(2), "idle");
    h.open_bot();

    let (prof0, _) = h.rt.presented("overview-profile").unwrap();
    let (ctx0, _) = h.rt.presented("section-context").unwrap();
    let gap_before = ctx0[1] - (prof0[1] + prof0[3]);

    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    assert!(h.rt.state.overview.compaction_was_running.contains("s1"));
    h.emit(Event::CompactionCompleted {
        session_id: "s1".into(),
        summary: Some("Done".into()),
        tokens_after: Some(1000),
        compacted_message_count: Some(1),
    });
    h.drain();
    h.tick(1.0);

    assert!(
        !h.rt.state.overview.compaction_was_running.contains("s1"),
        "compaction_was_running entry must be removed after close settles"
    );
    assert!(
        !h.rt.state.overview.compaction_last.contains_key("s1"),
        "compaction_last entry must be removed after close settles"
    );
    let (prof1, _) = h.rt.presented("overview-profile").unwrap();
    let (ctx1, _) = h.rt.presented("section-context").unwrap();
    let gap_after = ctx1[1] - (prof1[1] + prof1[3]);
    assert!(
        (gap_after - gap_before).abs() < 1.5,
        "gap after ({gap_after}) must equal gap before ({gap_before})"
    );
}

#[test]
fn point3_opening_mid_turn_and_reconnecting_hydrate_running_tools() {
    let msgs = json!([
        {"id": "u1", "role": "user", "content": "Run tests", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "",
            "created_at": "2026-03-01T10:00:02Z",
            "tool_calls": [{
                "id": "c1",
                "tool_name": "shell",
                "arguments": {"command": "cargo test --lib"},
                "result": null,
                "is_error": false
            }]
        }
    ]);
    let mut h = Harness::new("s2c_p3", msgs, "running");
    h.open_bot();
    let txt = h.a11y_text();
    assert!(
        txt.contains("Running command") && txt.contains("cargo test --lib"),
        "opening mid-turn must show running command immediately"
    );

    // Lost connection clears running_tools; reconnect reloads and restores it.
    h.rt.update(|s, _| s.live(Incoming::Down));
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.chats["s1"].running_tools.is_empty());

    h.rt.update(|s, _| s.live(Incoming::Up));
    h.drain();
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.chats["s1"].running_tools.len(), 1);
    assert!(h.a11y_text().contains("Running command"));
}

#[test]
fn point4_hydrate_summary_progress_merges_without_regressing() {
    let mut h = Harness::new("s2c_p4", simple_msgs(2), "idle");
    h.open_bot();
    let initial_start = chrono::Utc::now().timestamp_millis() - 10_000;
    h.rt.update(move |s, _| {
        let c = s.chats.get_mut("s1").unwrap();
        c.summary_started_at_ms = Some(initial_start);
        c.summary_progress.writing = true;
        c.summary_progress.thinking = true;
        c.summary_progress.words = 50;
        c.summary_words = 50;
    });

    // Fewer words, earlier stage, start time within 2s -> keep live values.
    let bot_near: mahcode_app::model::types::Bot = serde_json::from_value(json!({
        "id": "b1", "session_id": "s1", "name": "Gardener", "status": "idle",
        "compacting": true,
        "summary_progress": {
            "compaction_ms": 11_000, "words": 20, "writing": false, "thinking": true, "queued": false
        }
    }))
    .unwrap();
    h.rt.update(move |s, _| {
        s.apply(Reply::Bots(Ok(vec![bot_near])));
    });
    let c = &h.rt.state.chats["s1"];
    assert_eq!(c.summary_progress.stage(), SummaryProgressStage::Writing);
    assert_eq!(c.summary_progress.words, 50);
    assert_eq!(c.summary_started_at_ms, Some(initial_start));

    // Start time differs by > 2s -> update it.
    let bot_far: mahcode_app::model::types::Bot = serde_json::from_value(json!({
        "id": "b1", "session_id": "s1", "name": "Gardener", "status": "idle",
        "compacting": true,
        "summary_progress": {
            "compaction_ms": 20_000, "words": 80, "writing": true, "thinking": true, "queued": false
        }
    }))
    .unwrap();
    h.rt.update(move |s, _| {
        s.apply(Reply::Bots(Ok(vec![bot_far])));
    });
    let c = &h.rt.state.chats["s1"];
    assert_eq!(c.summary_progress.words, 80);
    let updated_elapsed = chrono::Utc::now().timestamp_millis() - c.summary_started_at_ms.unwrap();
    assert!((18_500..=21_500).contains(&updated_elapsed));
}

#[test]
fn point5_token_estimates_increment_and_reset_per_step() {
    let mut h = Harness::new("s2c_p5", simple_msgs(2), "idle");
    h.open_bot();
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    h.emit(Event::ThinkingDelta {
        session_id: "s1".into(),
        message_id: "step1".into(),
        delta: "a".repeat(4800),
    });
    assert!(
        h.a11y_text().contains("~1.2k tok"),
        "expected ~1.2k tok for 4800 chars"
    );

    // New step resets counter.
    h.emit(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "step2".into(),
        delta: "short".into(),
    });
    assert_eq!(h.rt.state.chats["s1"].streaming_thinking_len, 0);
    assert_eq!(h.rt.state.chats["s1"].streaming_content_len, 5);
    assert!(!h.a11y_text().contains("~1.2k tok"));
}

#[test]
fn point6_arrow_open_for_and_scroll_into_view() {
    let mut h = Harness::new("s2c_p6", simple_msgs(2), "idle");
    h.open_bot();
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    h.emit(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "a1".into(),
        call_id: "c1".into(),
        tool_name: "shell".into(),
        arguments: Some(json!({"command": "echo one"})),
    });
    assert!(
        h.rt.presented("activity-line-arrow").is_some(),
        "expandable line must show disclosure arrow"
    );
    h.rt.click("activity-line");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.presented("activity-details").is_some());
    assert_eq!(
        h.rt.state.chats["s1"].activity_details_open_for,
        vec!["c1".to_owned()]
    );

    // Start c2 and finish c1: details belonged to c1, so they close.
    h.emit(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "a1".into(),
        call_id: "c2".into(),
        tool_name: "shell".into(),
        arguments: Some(json!({"command": "echo two"})),
    });
    h.emit(Event::ToolCompleted {
        session_id: "s1".into(),
        message_id: "a1".into(),
        call_id: "c1".into(),
        is_error: false,
        output: Some("one".into()),
    });
    assert!(h.rt.presented("activity-details").is_none());
    assert!(h.rt.state.chats["s1"].activity_details_open_for.is_empty());
}

#[test]
fn point8_running_turn_row_takes_no_space_above_activity_line() {
    let mut h = Harness::new("s2c_p8", simple_msgs(2), "idle");
    h.open_bot();
    let (msg_r, _) = h.rt.presented("m1").expect("last message m1");
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    let (line_r, _) = h.rt.presented("activity-line").expect("activity-line");
    let gap = line_r[1] - (msg_r[1] + msg_r[3]);
    assert!(
        (gap - 16.0).abs() < 2.0,
        "expected 16 px gap between last message and activity line, got {gap}"
    );
    // Balanced: the line stays clear of the composer.
    let (chat_r, _) = h.rt.presented("chat-s1").expect("chat");
    let below = chat_r[1] + chat_r[3] - (line_r[1] + line_r[3]);
    assert!(
        below >= 18.0,
        "the activity line must not hug the composer: {below} px below it"
    );
}

#[test]
fn point9_background_subagent_and_process_events_show_in_line() {
    let mut h = Harness::new("s2c_p9", simple_msgs(2), "idle");
    h.open_bot();
    h.emit(Event::ProcessStarted {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp1".into(),
            command: "cargo watch -x check".into(),
            status: "running".into(),
            started_at: "2026-03-01T10:00:00Z".into(),
            ..Default::default()
        },
    });
    assert!(h.a11y_text().contains("Waiting on 1 background process"));
    h.emit(Event::ProcessFinished {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp1".into(),
            command: "cargo watch -x check".into(),
            status: "exited".into(),
            started_at: "2026-03-01T10:00:00Z".into(),
            ..Default::default()
        },
    });
    assert!(!h.a11y_text().contains("background process"));

    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    h.emit(Event::SubagentSpawned {
        parent_session_id: "s1".into(),
        child_session_id: "sub1".into(),
        call_id: None,
        agent: "researcher".into(),
        model_id: None,
    });
    assert!(h.a11y_text().contains("Waiting for subagent researcher"));
    h.emit(Event::SubagentCompleted {
        parent_session_id: "s1".into(),
        child_session_id: "sub1".into(),
        success: true,
        summary: None,
    });
    assert!(!h.a11y_text().contains("Waiting for subagent"));
}

#[test]
fn point10_mid_turn_compaction_shows_stop_when_empty_and_send_when_typing() {
    let mut h = Harness::new("s2c_p10", simple_msgs(2), "idle");
    h.open_bot();
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    assert!(h.rt.presented("stop").is_some(), "Stop when draft is empty");
    assert!(h.rt.presented("send").is_none());

    h.rt.update(|s, _| s.draft = rune::TextEdit::new("hello"));
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.presented("send").is_some(), "Send when draft has text");
}

#[test]
fn point11_wheel_scroll_up_keeps_message_position_and_bottom_shows_line() {
    let mut h = Harness::new("s2c_p11", simple_msgs(40), "idle");
    h.open_bot();
    let (vx, vy) = (560.0, 400.0);
    h.rt.wheel(vx, vy, 400.0);
    h.rt.frame(1.0 / 60.0);
    h.rt.frame(1.0 / 60.0);
    assert!(
        !h.rt.state.chats["s1"].at_bottom,
        "wheel up must scroll away from the bottom"
    );

    // Pick a message row currently visible on screen.
    let anchor = (0..40)
        .map(|i| format!("m{i}"))
        .find(|k| {
            h.rt.presented(k)
                .is_some_and(|(r, _)| r[1] > 120.0 && r[1] < 600.0)
        })
        .expect("visible message after wheel up");
    let (before_r, _) = h.rt.presented(&anchor).unwrap();

    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    let (during_r, _) = h.rt.presented(&anchor).unwrap();
    h.emit(Event::CompactionCompleted {
        session_id: "s1".into(),
        summary: Some("done".into()),
        tokens_after: Some(1000),
        compacted_message_count: Some(2),
    });
    h.drain();
    h.tick(0.5);
    let (after_r, _) = h.rt.presented(&anchor).unwrap();
    assert!(
        (during_r[1] - before_r[1]).abs() < 2.0,
        "message moved on compaction start: {} -> {}",
        before_r[1],
        during_r[1]
    );
    assert!(
        (after_r[1] - before_r[1]).abs() < 2.0,
        "message moved on compaction end: {} -> {}",
        before_r[1],
        after_r[1]
    );

    // At the bottom: activity line appears on screen.
    let mut h_bot = Harness::new("s2c_p11_bot", simple_msgs(40), "idle");
    h_bot.open_bot();
    h_bot.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    let (line_r, _) = h_bot.rt.presented("activity-compaction").unwrap();
    assert!(
        line_r[1] + line_r[3] <= WIDE.1,
        "activity line must be on screen at bottom: {line_r:?}"
    );
}

#[test]
fn point12_escape_returns_focus_to_opener_or_draft_when_gone() {
    let mut h = Harness::new("s2c_p12", simple_msgs(2), "idle");
    h.open_bot();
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
        h.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        h.rt.frame(1.0 / 60.0);
        assert_eq!(
            h.rt.focused_key().as_deref(),
            Some(opener),
            "Escape must return focus to {opener}"
        );
    }

    // Open from activity-compaction, then end compaction so opener is gone -> focus draft.
    h.rt.click("activity-compaction");
    h.rt.frame(1.0 / 60.0);
    h.emit(Event::CompactionCompleted {
        session_id: "s1".into(),
        summary: Some("done".into()),
        tokens_after: Some(1000),
        compacted_message_count: Some(1),
    });
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    assert_eq!(
        h.rt.focused_key().as_deref(),
        Some("draft"),
        "Escape with gone opener must focus draft"
    );
}

#[test]
fn point13_clock_text_advances_from_0s_to_5s_with_and_without_reduced_motion() {
    for reduced in [false, true] {
        let mut h = Harness::new(&format!("s2c_p13_{reduced}"), simple_msgs(2), "idle");
        h.rt.set_system_reduced_motion(reduced);
        h.open_bot();
        h.emit(Event::CompactionStarted {
            session_id: "s1".into(),
        });
        h.emit(Event::WaitingMessagesChanged {
            session_id: "s1".into(),
            taken: vec![],
            messages: vec![WaitingMessage {
                id: "w1".into(),
                content: "Check herbs.".into(),
                can_force: false,
                forcing: false,
                after_compaction: true,
                hold_reason: None,
                ..Default::default()
            }],
        });
        let start_text = h.a11y_text();
        // The clock reads wall time, and a slow machine may need more than a second for the tick.
        let five_or_more = |t: &str| (5..60).any(|n| t.contains(&format!("{n}s")));
        assert!(
            start_text.contains("0s") && !five_or_more(&start_text),
            "reduced={reduced}: expected 0s initially"
        );

        // Pin start time 5s earlier to match wall clock advance deterministically.
        h.rt.update(|s, _| {
            let c = s.chats.get_mut("s1").unwrap();
            c.summary_started_at_ms = c.summary_started_at_ms.map(|ms| ms - 5_000);
        });
        h.tick(5.2);
        let after_text = h.a11y_text();
        assert!(
            five_or_more(&after_text),
            "reduced={reduced}: expected 5s or more after 5s tick in line, card, and waiting message"
        );
    }
}

#[test]
fn point14_failed_compaction_clears_line_card_and_button() {
    let mut h = Harness::new("s2c_p14", simple_msgs(2), "idle");
    h.open_bot();
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    assert!(h.rt.presented("activity-compaction").is_some());
    assert!(h.rt.presented("overview-compaction-card").is_some());

    h.emit(Event::ErrorOccurred {
        session_id: Some("s1".into()),
        message: "compaction failed".into(),
    });
    h.drain();
    h.rt.frame(1.0 / 60.0);

    assert!(!h.rt.state.bots[0].compacting);
    assert!(h.rt.presented("activity-compaction").is_none());
    assert!(h.rt.presented("overview-compaction-card").is_none());
    assert!(
        h.a11y_text().contains("Compact now"),
        "button must return to Compact now after failure"
    );
}

#[test]
fn section_a1_cyrillic_counts_utf16_units_not_bytes() {
    let mut h = Harness::new("s2c_a1_cyrillic", simple_msgs(2), "idle");
    h.open_bot();
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    // 2400 Cyrillic chars = 4800 UTF-8 bytes, but 2400 UTF-16 units (~600 tok, NOT ~1.2k tok).
    let russian = "П".repeat(2400);
    assert_eq!(russian.len(), 4800);
    assert_eq!(russian.encode_utf16().count(), 2400);
    h.emit(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "step1".into(),
        delta: russian,
    });
    assert_eq!(h.rt.state.chats["s1"].streaming_content_len, 2400);
    let txt = h.a11y_text();
    assert!(
        txt.contains("~600 tok"),
        "expected ~600 tok for 2400 Cyrillic chars, saw: {txt}"
    );
    assert!(!txt.contains("~1.2k tok"));
}

#[test]
fn section_a2_loads_background_processes_on_open_and_reconnect_without_duplicate() {
    let source = write_fixtures("s2c_a2_procs", simple_msgs(2), "idle");
    let Source::Fixtures(dir) = &source else {
        panic!("expected fixtures source");
    };
    let procs = json!([
        {
            "id": "bp1",
            "command": "cargo watch -x test",
            "status": "running",
            "started_at": "2026-03-01T10:00:00Z"
        },
        {
            "id": "bp_done",
            "command": "echo done",
            "status": "exited",
            "started_at": "2026-03-01T09:50:00Z"
        }
    ]);
    std::fs::write(dir.join("processes_s1.json"), procs.to_string()).unwrap();

    let (send, requests) = mpsc::channel();
    let (ctx_tx, _ctx_rx) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.overview.connect_context(ctx_tx);
    state.online = true;
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);

    let mut spec = AppSpec::without_init("step2c_a2", WIDE, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(WIDE, Env::new(true, 1.0));
    rt.frame(0.0);

    // Open chat -> exactly one Processes request issued.
    rt.update(|s, _| s.select("b1"));
    let mut count = 0;
    let mut queued = Vec::new();
    while let Ok(req) = requests.try_recv() {
        if matches!(&req, Request::Processes { session_id } if session_id == "s1") {
            count += 1;
        }
        queued.push(req);
    }
    assert_eq!(count, 1, "expected exactly 1 Processes request on open");

    // Reconnect while first request is still in flight -> must NOT issue a second request.
    rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    while let Ok(req) = requests.try_recv() {
        if matches!(&req, Request::Processes { session_id } if session_id == "s1") {
            count += 1;
        }
        queued.push(req);
    }
    assert_eq!(
        count, 1,
        "must not issue duplicate Processes request while in flight"
    );

    // Serve queued requests -> only running process is kept.
    rt.update(|s, _| {
        for req in queued.drain(..) {
            if let Some(reply) = loader::fetch(&source, req) {
                s.apply(reply);
            }
        }
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.chats["s1"].background_processes.len(), 1);
    assert_eq!(rt.state.chats["s1"].background_processes[0].id, "bp1");
    assert!(rt.a11y_json().contains("Waiting on 1 background process"));

    // After reply finishes, reconnect issues a fresh Processes request.
    rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    let mut reconnect_count = 0;
    while let Ok(req) = requests.try_recv() {
        if matches!(&req, Request::Processes { session_id } if session_id == "s1") {
            reconnect_count += 1;
        }
    }
    assert_eq!(
        reconnect_count, 1,
        "reconnect must reload Processes when none is in flight"
    );
}

#[test]
fn section_a3_idle_bot_with_background_process_advances_clock_over_3_seconds() {
    let mut h = Harness::new("s2c_a3_proc_clock", simple_msgs(2), "idle");
    h.open_bot();
    let started = chrono::Utc::now();
    h.emit(Event::ProcessStarted {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp1".into(),
            command: "cargo watch -x check".into(),
            status: "running".into(),
            started_at: started.to_rfc3339(),
            ..Default::default()
        },
    });
    assert!(
        h.rt.state.has_running_clock(),
        "has_running_clock() must be true for idle bot with running background process"
    );
    let t0 = h.a11y_text();
    assert!(
        t0.contains("Waiting on 1 background process") && t0.contains("0s"),
        "expected initial 0s, saw: {t0}"
    );

    // Move started_at_ms back 3s deterministically and tick the poll clock 3.2s.
    h.rt.update(|s, _| {
        let p = &mut s.chats.get_mut("s1").unwrap().background_processes[0];
        p.started_at_ms = p.started_at_ms.map(|ms| ms - 3_000);
    });
    h.tick(3.2);
    let t3 = h.a11y_text();
    assert!(
        t3.contains("Waiting on 1 background process") && t3.contains("3s"),
        "expected 3s after 3s tick, saw: {t3}"
    );
}

#[test]
fn running_turn_switches_from_working_to_waiting_after_3_seconds() {
    let mut h = Harness::new("s2c_a4_wait_switch", simple_msgs(2), "idle");
    h.open_bot();
    let started = chrono::Utc::now();
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    h.emit(Event::ProcessStarted {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp1".into(),
            command: "cargo watch -x check".into(),
            status: "running".into(),
            started_at: started.to_rfc3339(),
            ..Default::default()
        },
    });
    let t0 = h.a11y_text();
    assert!(
        t0.contains("Working…"),
        "expected Working immediately while quiet_for < 3s, saw: {t0}"
    );

    h.rt.update(|s, _| {
        let c = s.chats.get_mut("s1").unwrap();
        c.last_event_at_ms = c.last_event_at_ms.map(|ms| ms - 3_100);
    });
    h.tick(1.2);
    let t3 = h.a11y_text();
    assert!(
        t3.contains("Waiting on 1 background process"),
        "expected Waiting on 1 background process after 3s via clock, saw: {t3}"
    );
}
