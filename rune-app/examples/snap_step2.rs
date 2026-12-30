//! Headless screenshot helper for Step 2 (compaction line, overview card stages,
//! waiting message, model switch banner, and 360 px width).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::compaction::{ModelRetry, SummaryProgress};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage, WaitingMessage};
use mahcode_app::ui::{self, State, kit};
use rune::{App, AppSpec, Cx, col, row};
use serde_json::json;

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(".tmp/rune-app/snap-step2-fixtures").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener",
        "description": "Looks after plants and herbs", "icon": "avatar:201",
        "status": "idle", "context_enabled": false, "keep_recent_turns": 4,
        "context_tokens": 18400, "auto_compact_tokens": 32000,
        "selected_model": "openai/gpt-5"
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let msgs = json!([
        {"id": "m1", "role": "user", "content": "How are the ferns doing this week?", "created_at": "2026-03-01T10:00:00Z"},
        {"id": "m2", "role": "assistant", "content": "The ferns look healthy. Keep the soil lightly damp and avoid direct afternoon sun.", "created_at": "2026-03-01T10:01:00Z"},
        {"id": "m3", "role": "user", "content": "Should I repot the basil too?", "created_at": "2026-03-01T10:02:00Z"},
        {"id": "m4", "role": "assistant", "content": "Yes, a slightly wider pot with good drainage will give the roots room before summer.", "created_at": "2026-03-01T10:03:00Z"}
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
    match scene {
        "window" | "phone" | "waiting" => {
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::CompactionStarted {
                    session_id: "s1".into(),
                },
            )]));
            if let Some(chat) = state.chats.get_mut("s1") {
                chat.summary_started_at_ms = Some(now_ms - 14_000);
                chat.summary_progress = SummaryProgress {
                    words: 84,
                    writing: true,
                    thinking: true,
                    ..Default::default()
                };
            }
            if scene == "waiting" {
                state.live(Incoming::Messages(vec![ServerMessage::Event(
                    Event::WaitingMessagesChanged {
                        session_id: "s1".into(),
                        taken: vec![],
                        messages: vec![WaitingMessage {
                            id: "w1".into(),
                            content: "Also check the rosemary on the balcony.".into(),
                            can_force: true,
                            forcing: false,
                            after_compaction: true,
                            hold_reason: None,
                            ..Default::default()
                        }],
                    },
                )]));
            }
            if scene == "phone" {
                state.overview.set_open(ui::overview::Place::Page, false);
            }
        }
        "switch" => {
            if let Some(bot) = state.bots.iter_mut().find(|b| b.id == "b1") {
                bot.summarizing = true;
            }
            if let Some(chat) = state.chats.get_mut("s1") {
                chat.summary_started_at_ms = Some(now_ms - 9_000);
            }
        }
        _ => {}
    }
    state
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "window".into());
    if scene == "card" {
        let stage = std::env::var("SNAP_STAGE").unwrap_or_else(|_| "writing".into());
        let mut state = make_state("card");
        let now_ms = chrono::Utc::now().timestamp_millis();
        state.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::CompactionStarted {
                session_id: "s1".into(),
            },
        )]));
        if let Some(chat) = state.chats.get_mut("s1") {
            chat.summary_started_at_ms = Some(now_ms - 18_000);
            chat.summary_progress = match stage.as_str() {
                "reading" => SummaryProgress::default(),
                "thinking" => SummaryProgress {
                    thinking: true,
                    ..Default::default()
                },
                "writing" => SummaryProgress {
                    thinking: true,
                    writing: true,
                    words: 142,
                    ..Default::default()
                },
                "waiting" => SummaryProgress {
                    queued: true,
                    ..Default::default()
                },
                "retry" => SummaryProgress {
                    retry: Some(ModelRetry {
                        attempt: 2,
                        max_retries: 3,
                        retry_in_seconds: 8,
                        error: "rate limited".into(),
                    }),
                    ..Default::default()
                },
                _ => SummaryProgress::default(),
            };
        }
        let view = move |s: &State, cx: &mut Cx<State>| {
            let theme = kit::Theme::new(cx.env().system_dark);
            let reduced = cx.is_reduced_motion();
            col()
                .w_full()
                .h_full()
                .center()
                .padding(kit::space::L)
                .fill(theme.panel)
                .child(row().w(288.0).child(ui::overview::compaction::card(
                    s, &s.bots[0], &theme, reduced,
                )))
        };
        App::new(AppSpec::without_init("card", (336.0, 128.0), view))
            .init(move || state)
            .app_id("mahcode-snap-step2-card")
            .run();
        return;
    }

    let size = if scene == "phone" {
        (360.0, 760.0)
    } else {
        (1200.0, 760.0)
    };
    let state = make_state(&scene);
    App::new(AppSpec::without_init("step2", size, ui::view))
        .init(move || state)
        .app_id("mahcode-snap-step2")
        .run();
}
