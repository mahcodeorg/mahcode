//! Headless screenshot helper for Part 3 merge verification (`.tmp/rune-app/shots-merge/`).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::compaction::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus,
};
use mahcode_app::model::context::ContextReply;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec};
use serde_json::json;

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(".tmp/rune-app/snap-merge-fixtures").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener",
        "description": "Looks after plants and sensors", "icon": "avatar:201",
        "status": "running", "context_enabled": true, "keep_recent_turns": 4,
        "context_tokens": 18240, "auto_compact_tokens": 32000,
        "selected_model": "openai/gpt-5"
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let msgs = json!([
        {"id": "m1", "role": "user", "content": "Update src/main.rs and add a small config helper.", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "m2", "role": "assistant", "content": "Updating both files now.", "created_at": "2026-03-01T10:00:04Z",
            "tool_calls": [
                {
                    "id": "tc-edit",
                    "tool_name": "edit",
                    "arguments": {
                        "path": "src/main.rs",
                        "old_string": "fn main() {\n    println!(\"hello\");\n}",
                        "new_string": "fn main() {\n    let cfg = config::load();\n    println!(\"hello {}\", cfg.name);\n}"
                    },
                    "result": "Updated src/main.rs",
                    "is_error": false
                },
                {
                    "id": "tc-write",
                    "tool_name": "write",
                    "arguments": {
                        "path": "src/config.rs",
                        "content": "pub struct Config {\n    pub name: &'static str,\n}\n\npub fn load() -> Config {\n    Config { name: \"garden\" }\n}\n"
                    },
                    "result": "Wrote src/config.rs",
                    "is_error": false
                }
            ]
        }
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
    state.expanded.insert("t-m2".into());
    if let Some(c) = state.chats.get_mut("s1") {
        c.open_turns.insert("m2".into());
    }

    let now_ms = chrono::Utc::now().timestamp_millis();
    let emit = |st: &mut State, ev: Event| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(ev)]));
    };

    match scene {
        "edit-write-status" => {
            emit(
                &mut state,
                Event::ToolStarted {
                    session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "tc-live".into(),
                    tool_name: "edit".into(),
                    arguments: Some(json!({ "path": "src/main.rs" })),
                },
            );
            if let Some(c) = state.chats.get_mut("s1")
                && let Some(t) = c.running_tools.last_mut()
            {
                t.started_at_ms = Some(now_ms - 6_000);
            }
        }
        "compacting-overview" => {
            emit(
                &mut state,
                Event::CompactionStarted {
                    session_id: "s1".into(),
                },
            );
            if let Some(c) = state.chats.get_mut("s1") {
                c.summary_started_at_ms = Some(now_ms - 8_000);
            }
        }
        "phone-sheet" | "failed-modal" => {
            emit(
                &mut state,
                Event::CompactionStarted {
                    session_id: "s1".into(),
                },
            );
            state.open_compaction_live_from("s1", Some("activity-compaction"));
            let generation = state.overview.compaction_live.as_ref().unwrap().generation;
            let input = CompactionLiveInput {
                total_messages: 18,
                older_message_count: 14,
                kept_tail_count: 4,
                kept_turns: 2,
                tokens_before: 16_400,
                context_tokens_before: Some(18_240),
                has_previous_checkpoint: true,
                previous_checkpoint_chars: 64,
                previous_checkpoint_preview: Some("Prior checkpoint notes.".into()),
                input_chars: 14_280,
                older_messages: vec![CompactionInputItem {
                    role: "user".into(),
                    chars: 80,
                    preview: "Check sensor logs.".into(),
                    created_at: 100,
                }],
                omitted_messages: 13,
            };
            let snap = if scene == "failed-modal" {
                CompactionLiveSnapshot {
                    seq: Some(1),
                    active: false,
                    status: CompactionLiveStatus::Failed,
                    model: Some("anthropic/claude".into()),
                    started_at_ms: now_ms - 12_000,
                    elapsed_ms: 12_000,
                    stage: CompactionLiveStage::Reading,
                    attempt: 1,
                    input: Some(input),
                    error: Some("Compaction model returned HTTP 503: upstream overloaded.".into()),
                    ..Default::default()
                }
            } else {
                let text = "## Summary\n- Updated src/main.rs to load Config.\n- Added src/config.rs helper.\n- Next: verify tests";
                CompactionLiveSnapshot {
                    seq: Some(1),
                    active: true,
                    status: CompactionLiveStatus::Running,
                    model: Some("anthropic/claude".into()),
                    started_at_ms: now_ms - 12_000,
                    elapsed_ms: 12_000,
                    stage: CompactionLiveStage::Writing,
                    attempt: 1,
                    input: Some(input),
                    output_text: text.into(),
                    output_chars: text.chars().count() as u64,
                    words: 15,
                    ..Default::default()
                }
            };
            state.apply_context_reply(
                generation,
                ContextReply::CompactionLive {
                    session_id: "s1".into(),
                    result: Ok(Some(snap)),
                },
            );
        }
        _ => {}
    }
    state
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "edit-write-status".into());
    let dark = std::env::var("SNAP_THEME").unwrap_or_else(|_| "dark".into()) != "light";
    let size = if scene == "phone-sheet" {
        (360.0, 640.0)
    } else {
        (1200.0, 800.0)
    };
    let state = make_state(&scene, dark);
    let mut spec = AppSpec::without_init("merge", size, ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-snap-merge")
        .run();
}
