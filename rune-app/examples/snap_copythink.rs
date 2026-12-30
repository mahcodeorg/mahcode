//! Headless screenshot helper for PARITY items 5 (copy) and 6 (live thinking).
//! `SNAP_SCENE` = messages | code | running | done; hover and presses come from `--script`.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec};
use serde_json::{Value, json};

const THOUGHT: &str = "The beds are dry on the south side.\n\
    Morning watering keeps the leaves from staying wet overnight.\n\
    So the schedule should move to 06:30 and keep the evening mist off.";

const CODE: &str = "Here is the new schedule:\n\n```toml\n[beds.south]\nstart = \"06:30\"\nminutes = 12\n```\n\nIt starts tomorrow.";

fn turn(scene: &str, answered: bool) -> Value {
    let (text, thinking) = match scene {
        "running" => ("", Some(THOUGHT)),
        "done" => ("I moved the watering to the morning.", Some(THOUGHT)),
        "code" => (CODE, None),
        _ => ("I checked the sensors. The south beds need water.", None),
    };
    let mut messages = vec![json!({"id": "m1", "role": "user",
        "content": "Please check the greenhouse setup.",
        "created_at": "2026-12-30T10:00:00Z", "tool_calls": []})];
    if answered {
        messages.push(json!({"id": "m2", "role": "assistant", "content": text,
            "thinking": thinking, "created_at": "2026-12-30T10:00:05Z", "tool_calls": []}));
    }
    Value::Array(messages)
}

fn make_state(scene: &str) -> State {
    let dir = PathBuf::from("../.tmp/copythink/snap-fixtures").join(scene);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    let running = scene == "running" || scene == "done";
    let bots = |status: &str| {
        json!([{"id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants and herbs", "icon": "avatar:201",
            "status": status, "selected_model": "anthropic/claude-sonnet-4-6"}])
    };
    write("bots.json", bots(if running { "running" } else { "idle" }));
    write("projects.json", json!([]));
    write("sessions.json", json!([]));
    write("models.json", json!([]));
    write("m_s1.json", turn(scene, true));
    let source = Source::Fixtures(dir.clone());
    let (send, requests) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    mahcode_app::model::sidebar::worker::fetch_all_sync(&source, |want, result| {
        state.apply_sidebar(&want, result);
    });
    state.sidebar.seed_collapsed();
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    state.online = true;
    state.lost = false;
    state.overview.set_open(ui::overview::Place::Page, false);
    let live = |state: &mut State, event: Event| {
        state.live(Incoming::Messages(vec![ServerMessage::Event(event)]));
    };
    if running {
        live(
            &mut state,
            Event::ThinkingDelta {
                session_id: "s1".into(),
                message_id: "m2".into(),
                delta: " ".into(),
            },
        );
    }
    if scene == "done" {
        // The step began eight seconds ago.
        let chat = state.chats.get_mut("s1").unwrap();
        chat.steps.timed.get_mut("m2").unwrap().started_ms -= 8_000;
        write("bots.json", bots("idle"));
        live(
            &mut state,
            Event::SessionStatusChanged {
                session_id: "s1".into(),
                status: "idle".into(),
            },
        );
    }
    loader::serve_pending(&mut state, &requests, &source);
    state
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "messages".into());
    let size = if std::env::var("SNAP_WIDTH").as_deref() == Ok("390") {
        (390.0, 844.0)
    } else {
        (1200.0, 800.0)
    };
    let mut state = make_state(&scene);
    if std::env::var("SNAP_TEXT").as_deref() == Ok("large") {
        state.app_prefs.font_size = mahcode_app::model::app_prefs::FontSizePref::Large;
    }
    let mut spec = AppSpec::without_init("copythink", size, ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-snap-copythink")
        .run();
}
