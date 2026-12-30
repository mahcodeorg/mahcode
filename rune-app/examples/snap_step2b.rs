//! Headless screenshot helper for Step 2b (full ActivityLine states, mid-turn compaction,
//! model-switch small card, both cards open, 360 px, and 3x enlarged shimmer sheet).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::compaction::SummaryProgress;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, QuestionOption, ServerMessage};
use mahcode_app::ui::overview::context_state::UpdatePhase;
use mahcode_app::ui::{self, PendingQuestion, State, kit};
use rune::{App, AppSpec, Cx, col};
use serde_json::json;

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(".tmp/rune-app/snap-step2b-fixtures").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener",
        "description": "Looks after plants and herbs", "icon": "avatar:201",
        "status": "idle", "context_enabled": true, "keep_recent_turns": 4,
        "context_tokens": 18400, "auto_compact_tokens": 32000,
        "selected_model": "openai/gpt-5"
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let msgs = json!([
        {"id": "m1", "role": "user", "content": "Check the ferns and run the garden sensor tests.", "created_at": "2026-03-01T10:00:00Z"},
        {"id": "m2", "role": "assistant", "content": "Sure, inspecting moisture readings now.", "created_at": "2026-03-01T10:01:00Z"}
    ]);
    std::fs::write(dir.join("m_s1.json"), msgs.to_string()).unwrap();
    Source::Fixtures(dir)
}

fn make_state(scene: &str) -> State {
    let source = fixtures(scene);
    let (tx, rx) = mpsc::channel();
    let (ctx_tx, _ctx_rx) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.overview.connect_context(ctx_tx);
    state.online = true;
    state.retry();
    loader::serve_pending(&mut state, &rx, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &rx, &source);

    let now_ms = chrono::Utc::now().timestamp_millis();
    let start_running = |st: &mut State| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionStatusChanged {
                session_id: "s1".into(),
                status: "running".into(),
            },
        )]));
    };

    match scene {
        "thinking" => {
            start_running(&mut state);
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::ThinkingDelta {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    delta: "Evaluating humidity curve.".into(),
                },
            )]));
            if let Some(c) = state.chats.get_mut("s1") {
                c.phase = Some(mahcode_app::model::activity::StreamPhase::Thinking {
                    since_ms: now_ms - 12_000,
                });
            }
        }
        "tool" => {
            start_running(&mut state);
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::ToolStarted {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    call_id: "c1".into(),
                    tool_name: "shell".into(),
                    arguments: Some(json!({ "command": "cargo test --workspace" })),
                },
            )]));
            if let Some(c) = state.chats.get_mut("s1")
                && let Some(t) = c.running_tools.first_mut()
            {
                t.started_at_ms = Some(now_ms - 63_000);
            }
        }
        "writing" => {
            start_running(&mut state);
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::TokenDelta {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    delta: "The ferns are healthy.".into(),
                },
            )]));
            if let Some(c) = state.chats.get_mut("s1") {
                c.phase = Some(mahcode_app::model::activity::StreamPhase::Writing {
                    since_ms: now_ms - 7_000,
                });
            }
        }
        "question" => {
            start_running(&mut state);
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::QuestionRequested {
                    session_id: "s1".into(),
                    message_id: "m1".into(),
                    call_id: "q1".into(),
                    question: "Should I water the rosemary too?".into(),
                    options: vec![QuestionOption {
                        label: "Yes".into(),
                        ..Default::default()
                    }],
                    multi: false,
                },
            )]));
            if let Some(c) = state.chats.get_mut("s1") {
                c.question = Some(PendingQuestion {
                    message_id: "m1".into(),
                    call_id: "q1".into(),
                    question: "Should I water the rosemary too?".into(),
                    options: vec![
                        QuestionOption {
                            label: "Yes".into(),
                            ..Default::default()
                        },
                        QuestionOption {
                            label: "No".into(),
                            ..Default::default()
                        },
                    ],
                    multi: false,
                    offline_error: false,
                });
            }
        }
        "quiet" => {
            start_running(&mut state);
            if let Some(c) = state.chats.get_mut("s1") {
                c.last_event_at_ms = Some(now_ms - 35_000);
                c.turn_started_at_ms = Some(now_ms - 35_000);
            }
        }
        "mid-turn-compact" | "phone" => {
            start_running(&mut state);
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::CompactionStarted {
                    session_id: "s1".into(),
                },
            )]));
            if let Some(c) = state.chats.get_mut("s1") {
                c.summary_started_at_ms = Some(now_ms - 18_000);
                c.summary_progress = SummaryProgress {
                    words: 92,
                    writing: true,
                    thinking: true,
                    ..Default::default()
                };
            }
            if scene == "phone" {
                state.overview.set_open(ui::overview::Place::Page, false);
            }
        }
        "switch" => {
            if let Some(bot) = state.bots.iter_mut().find(|b| b.id == "b1") {
                bot.summarizing = true;
            }
            if let Some(c) = state.chats.get_mut("s1") {
                c.summary_started_at_ms = Some(now_ms - 9_000);
            }
        }
        "both-cards" => {
            state.overview.update_card.bot_id = "b1".into();
            state.overview.update_card.phase = UpdatePhase::Running;
            state.overview.update_card.was_updating = true;
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::CompactionStarted {
                    session_id: "s1".into(),
                },
            )]));
            if let Some(c) = state.chats.get_mut("s1") {
                c.summary_started_at_ms = Some(now_ms - 14_000);
                c.summary_progress = SummaryProgress {
                    words: 80,
                    writing: true,
                    thinking: true,
                    ..Default::default()
                };
            }
        }
        _ => {}
    }
    state
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "thinking".into());
    if scene == "shimmer-strip" {
        let view = |_: &(), cx: &mut Cx<()>| {
            let theme = kit::Theme::new(cx.env().system_dark);
            col().w_full().h_full().center().fill(theme.canvas).child(
                rune::row()
                    .w(120.0)
                    .pb(20.0)
                    .child(kit::activity_line(
                        &theme,
                        kit::ActivityLine {
                            key: "act-strip",
                            label: "Thinking",
                            detail: None,
                            elapsed_ms: Some(12_000),
                            tokens: None,
                            active: true,
                            reduced_motion: false,
                            expandable: false,
                            expanded: false,
                            aria_label: None,
                            touch: false,
                        },
                        None::<fn(&mut ())>,
                    ))
                    .scale(3.0),
            )
        };
        App::new(AppSpec::without_init("strip", (360.0, 120.0), view))
            .init(|| ())
            .app_id("mahcode-snap-step2b-strip")
            .run();
        return;
    }

    let size = if scene == "phone" {
        (360.0, 760.0)
    } else {
        (1200.0, 760.0)
    };
    let state = make_state(&scene);
    let mut spec = AppSpec::without_init("step2b", size, ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-snap-step2b")
        .run();
}
