//! Headless Runtime tests for Step 2b: full `ActivityLine` precedence, tool detail toggling,
//! no duplicate "Working…" row, compaction during a running turn, and 500-message streaming perf.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use mahcode_app::loader;
use mahcode_app::model::context::StampedContextCommand;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, QuestionOption, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 820.0);

fn fixtures(name: &str, msg_count: usize) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener",
        "description": "Looks after plants", "icon": "avatar:201",
        "status": "idle", "context_enabled": true, "keep_recent_turns": 4,
        "context_tokens": 12000, "auto_compact_tokens": 32000
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let mut msgs = Vec::with_capacity(msg_count);
    for i in 0..msg_count {
        msgs.push(json!({
            "id": format!("m{i}"),
            "role": if i % 2 == 0 { "user" } else { "assistant" },
            "content": format!("Message {i} about greenhouse watering."),
            "created_at": "2026-03-01T10:00:00Z"
        }));
    }
    std::fs::write(dir.join("m_s1.json"), serde_json::to_string(&msgs).unwrap()).unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    _ctx_rx: Receiver<StampedContextCommand>,
    source: Source,
}

impl Harness {
    fn new(name: &str, msg_count: usize) -> Self {
        let source = fixtures(name, msg_count);
        let (send, requests) = mpsc::channel();
        let (ctx_tx, ctx_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect_context(ctx_tx);
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("step2b", WIDE, ui::view);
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

    fn open_bot(&mut self) {
        self.rt.update(|s, _| s.select("b1"));
        let reqs = &self.requests;
        let src = &self.source;
        self.rt.update(|s, _| loader::serve_pending(s, reqs, src));
        self.rt.frame(1.0 / 60.0);
    }

    fn emit(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }
}

#[test]
fn running_turn_shows_one_line_and_compaction_wins_mid_turn() {
    let mut h = Harness::new("s2b_flow", 4);
    h.open_bot();

    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    assert!(h.rt.presented("activity-line").is_some());

    // Thinking
    h.emit(Event::ThinkingDelta {
        session_id: "s1".into(),
        message_id: "a1".into(),
        delta: "Checking soil moisture.".into(),
    });
    assert!(h.rt.presented("activity-line").is_some());

    // Tool started -> expandable details open by click and keyboard.
    h.emit(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "a1".into(),
        call_id: "c1".into(),
        tool_name: "shell".into(),
        arguments: Some(json!({ "command": "cargo test" })),
    });
    assert!(h.rt.presented("activity-details").is_none());
    h.rt.click("activity-line");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.presented("activity-details").is_some());
    // Keyboard Enter closes details when focused.
    h.rt.update(|_, tx| tx.focus("activity-line", true));
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.focused_key().as_deref(), Some("activity-line"));
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    assert!(
        h.rt.state.chats["s1"].activity_details_open_for.is_empty(),
        "Enter should toggle activity_details_open_for off"
    );

    // Compaction in the middle of a running turn shows "Compacting context…".
    h.emit(Event::CompactionStarted {
        session_id: "s1".into(),
    });
    assert!(h.rt.presented("activity-compaction").is_some());
    assert!(h.rt.presented("activity-line").is_none());

    // Question wins over compaction.
    h.emit(Event::QuestionRequested {
        session_id: "s1".into(),
        message_id: "m1".into(),
        call_id: "q1".into(),
        question: "Water the ferns?".into(),
        options: vec![QuestionOption {
            label: "Yes".into(),
            ..Default::default()
        }],
        multi: false,
    });
    assert!(h.rt.presented("activity-line").is_some());
}

#[test]
fn streaming_500_messages_for_10s_frame_time() {
    let mut h = Harness::new("s2b_500", 500);
    h.open_bot();
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "running".into(),
    });
    h.emit(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a1".into(),
        delta: "Starting ".into(),
    });

    let mut times_ms = Vec::with_capacity(600);
    for i in 0..600 {
        if i % 6 == 0 {
            h.rt.update(move |s, _| {
                s.live(Incoming::Messages(vec![ServerMessage::Event(
                    Event::TokenDelta {
                        session_id: "s1".into(),
                        message_id: "a1".into(),
                        delta: "word ".into(),
                    },
                )]));
            });
        }
        let t0 = Instant::now();
        h.rt.frame(1.0 / 60.0);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    times_ms.sort_by(|a, b| a.total_cmp(b));
    let mean = times_ms.iter().sum::<f64>() / times_ms.len() as f64;
    let p95 = times_ms[(times_ms.len() * 95) / 100];
    println!("500-msg streaming 600 frames: mean={mean:.3}ms p95={p95:.3}ms");
    assert!(h.rt.presented("activity-line").is_some());
}
