//! Headless screenshot helper for Step 2c (dark and light at 2x).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::activity::StreamPhase;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec};
use serde_json::json;

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(".tmp/rune-app/snap-step2c-fixtures").join(name);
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

fn make_state(scene: &str, dark: bool) -> State {
    let source = fixtures(scene);
    let (tx, rx) = mpsc::channel();
    let (ctx_tx, _ctx_rx) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.dark = Some(dark);
    state.overview.connect_context(ctx_tx);
    state.online = true;
    state.retry();
    loader::serve_pending(&mut state, &rx, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &rx, &source);

    let now_ms = chrono::Utc::now().timestamp_millis();
    let emit = |st: &mut State, ev: Event| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(ev)]));
    };
    let start_running = |st: &mut State| {
        emit(
            st,
            Event::SessionStatusChanged {
                session_id: "s1".into(),
                status: "running".into(),
            },
        );
    };

    match scene {
        "details-open" => {
            start_running(&mut state);
            emit(
                &mut state,
                Event::ToolStarted {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    call_id: "c1".into(),
                    tool_name: "shell".into(),
                    arguments: Some(json!({ "command": "cargo test --workspace -- --nocapture" })),
                },
            );
            if let Some(c) = state.chats.get_mut("s1") {
                if let Some(t) = c.running_tools.first_mut() {
                    t.started_at_ms = Some(now_ms - 18_000);
                }
                c.activity_details_open_for = vec!["c1".into()];
            }
        }
        "two-commands" => {
            start_running(&mut state);
            emit(
                &mut state,
                Event::ToolStarted {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    call_id: "c1".into(),
                    tool_name: "shell".into(),
                    arguments: Some(json!({ "command": "cargo check --workspace" })),
                },
            );
            emit(
                &mut state,
                Event::ToolStarted {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    call_id: "c2".into(),
                    tool_name: "shell".into(),
                    arguments: Some(json!({ "command": "cargo clippy --all-targets" })),
                },
            );
            if let Some(c) = state.chats.get_mut("s1") {
                if let Some(t) = c.running_tools.get_mut(0) {
                    t.started_at_ms = Some(now_ms - 24_000);
                }
                if let Some(t) = c.running_tools.get_mut(1) {
                    t.started_at_ms = Some(now_ms - 9_000);
                }
            }
        }
        "thinking-tokens" => {
            start_running(&mut state);
            emit(
                &mut state,
                Event::ThinkingDelta {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    delta: "t".repeat(4800),
                },
            );
            if let Some(c) = state.chats.get_mut("s1") {
                c.phase = Some(StreamPhase::Thinking {
                    since_ms: now_ms - 14_000,
                });
            }
        }
        "overview-reading" => {
            emit(
                &mut state,
                Event::CompactionStarted {
                    session_id: "s1".into(),
                },
            );
            if let Some(c) = state.chats.get_mut("s1") {
                c.summary_started_at_ms = Some(now_ms - 6_000);
            }
        }
        "overview-after" => {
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
                    summary: Some("Condensed prior greenhouse discussion.".into()),
                    tokens_after: Some(6200),
                    compacted_message_count: Some(2),
                },
            );
            // Simulate 1s after completion: slot and cache already removed by poll.
            state.overview.compaction_was_running.remove("s1");
            state.overview.compaction_last.remove("s1");
            state.overview.compaction_hide_at.remove("s1");
        }
        "phone-long-cmd" => {
            start_running(&mut state);
            emit(
                &mut state,
                Event::ToolStarted {
                    session_id: "s1".into(),
                    message_id: "a1".into(),
                    call_id: "c1".into(),
                    tool_name: "shell".into(),
                    arguments: Some(json!({
                        "command": "cargo test --workspace --all-targets --features strict_mode -- --nocapture --test-threads=1"
                    })),
                },
            );
            if let Some(c) = state.chats.get_mut("s1")
                && let Some(t) = c.running_tools.first_mut()
            {
                t.started_at_ms = Some(now_ms - 42_000);
            }
            state.overview.set_open(ui::overview::Place::Page, false);
        }
        _ => {}
    }
    state
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "details-open".into());
    let dark = std::env::var("SNAP_THEME").unwrap_or_else(|_| "dark".into()) != "light";
    let size = if scene == "phone-long-cmd" {
        (360.0, 760.0)
    } else {
        (1200.0, 760.0)
    };
    let state = make_state(&scene, dark);
    let mut spec = AppSpec::without_init("step2c", size, ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-snap-step2c")
        .run();
}
