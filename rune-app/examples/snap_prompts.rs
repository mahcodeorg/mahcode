//! Headless screenshot helper for PARITY item 2 (question, multi, permission, automation).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, PermissionCapability, QuestionOption, ServerMessage};
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec};
use serde_json::json;

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(".tmp/prompts2/snap-fixtures").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: serde_json::Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([{
            "id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants and herbs", "icon": "avatar:201",
            "status": "idle", "selected_model": "anthropic/claude-sonnet-4-6"
        }]),
    );
    write("projects.json", json!([{"id": "p1", "name": "greenhouse"}]));
    write(
        "workspaces_p1.json",
        json!([{"id": "w1", "project_id": "p1", "kind": "primary", "name": "greenhouse"}]),
    );
    write("sessions.json", json!([]));
    write(
        "m_s1.json",
        json!([
            {"id": "m1", "role": "user", "content": "Please check the greenhouse setup.",
             "created_at": "2026-12-30T10:00:00Z", "tool_calls": []},
            {"id": "m2", "role": "assistant", "content": "I checked the sensors and have a quick question before updating the schedule.",
             "created_at": "2026-12-30T10:00:05Z", "tool_calls": []}
        ]),
    );
    write("models.json", json!([]));
    Source::Fixtures(dir)
}

fn make_state(scene: &str) -> State {
    let source = fixtures(scene);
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

    match scene {
        "question" => {
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::QuestionRequested {
                    session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "q1".into(),
                    question: "Which irrigation schedule should we use for the tomatoes?".into(),
                    options: vec![
                        QuestionOption {
                            label: "Morning drip (06:30)".into(),
                            description: "Best for root absorption before midday heat.".into(),
                            recommended: true,
                        },
                        QuestionOption {
                            label: "Evening mist (19:00)".into(),
                            description: "Lighter misting; higher humidity overnight.".into(),
                            recommended: false,
                        },
                    ],
                    multi: false,
                },
            )]));
        }
        "multi" => {
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::QuestionRequested {
                    session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "q2".into(),
                    question: "Which sensors should be included in the daily report?".into(),
                    options: vec![
                        QuestionOption {
                            label: "Soil moisture".into(),
                            description: "Beds A–D capacitive probes".into(),
                            recommended: true,
                        },
                        QuestionOption {
                            label: "Ambient temperature".into(),
                            description: "Canopy and floor thermistors".into(),
                            recommended: true,
                        },
                        QuestionOption {
                            label: "PAR light".into(),
                            description: "Roof quantum sensor".into(),
                            recommended: false,
                        },
                    ],
                    multi: true,
                },
            )]));
            if let Some(d) = state
                .chats
                .get_mut("s1")
                .and_then(|c| c.question_draft.as_mut())
            {
                d.free_text = rune::TextEdit::new("Also include battery voltage.");
            }
        }
        "permission" => {
            state.live(Incoming::Messages(vec![
                ServerMessage::PermissionRequested {
                    request_id: "r1".into(),
                    session_id: "s1".into(),
                    prompt_session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "c1".into(),
                    tool_name: "write_file".into(),
                    canonical_target: "/home/demo/greenhouse-configs/schedules/tomatoes.json"
                        .into(),
                    suggested_directory: "/home/demo/greenhouse-configs/schedules".into(),
                    capability: PermissionCapability::Write,
                    detail: None,
                },
            ]));
        }
        "automation" => {
            state.live(Incoming::Messages(vec![ServerMessage::PermissionRequested {
                request_id: "r2".into(),
                session_id: "s1".into(),
                prompt_session_id: "s1".into(),
                message_id: "m2".into(),
                call_id: "c2".into(),
                tool_name: "create_automation".into(),
                canonical_target: "morning-watering".into(),
                suggested_directory: String::new(),
                capability: PermissionCapability::Automation,
                detail: Some(
                    "Name: Morning watering check\nCron: 30 6 * * *\nPrompt: Check soil moisture and water if below 35%."
                        .into(),
                ),
            }]));
        }
        "shell" => {
            state.live(Incoming::Messages(vec![
                ServerMessage::PermissionRequested {
                    request_id: "r3".into(),
                    session_id: "s1".into(),
                    prompt_session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "c3".into(),
                    tool_name: "shell".into(),
                    canonical_target: "/home/demo/greenhouse".into(),
                    suggested_directory: "/home/demo/greenhouse".into(),
                    capability: PermissionCapability::Shell,
                    detail: Some("python3 scripts/calibrate_sensors.py --bed all --dry-run".into()),
                },
            ]));
        }
        "two" => {
            state.live(Incoming::Messages(vec![
                ServerMessage::PermissionRequested {
                    request_id: "r4".into(),
                    session_id: "s1".into(),
                    prompt_session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "c4".into(),
                    tool_name: "shell".into(),
                    canonical_target: "/home/demo/greenhouse".into(),
                    suggested_directory: "/home/demo/greenhouse".into(),
                    capability: PermissionCapability::Shell,
                    detail: Some("ls -la /home/demo/greenhouse-configs".into()),
                },
                ServerMessage::PermissionRequested {
                    request_id: "r5".into(),
                    session_id: "s1".into(),
                    prompt_session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "c5".into(),
                    tool_name: "write_file".into(),
                    canonical_target: "/home/demo/greenhouse-configs/alerts.toml".into(),
                    suggested_directory: "/home/demo/greenhouse-configs".into(),
                    capability: PermissionCapability::Write,
                    detail: None,
                },
            ]));
        }
        "ten_options" => {
            state.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::QuestionRequested {
                    session_id: "s1".into(),
                    message_id: "m2".into(),
                    call_id: "q10".into(),
                    question: "We found ten candidate cultivars for the north bench. Which ones should we prioritize for the winter trial based on cold tolerance and yield?".into(),
                    options: (1..=10)
                        .map(|i| QuestionOption {
                            label: format!("Cultivar #{i}"),
                            description: format!("Cold-hardy line {i} for north bench."),
                            recommended: i == 1,
                        })
                        .collect(),
                    multi: true,
                },
            )]));
        }
        _ => {}
    }
    state
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "question".into());
    let wide = std::env::var("SNAP_WIDTH").unwrap_or_else(|_| "wide".into());
    let size = if wide == "390" {
        (390.0, 844.0)
    } else {
        (1200.0, 800.0)
    };
    let mut state = make_state(&scene);
    if std::env::var("SNAP_TEXT").as_deref() == Ok("large") {
        state.app_prefs.font_size = mahcode_app::model::app_prefs::FontSizePref::Large;
    }
    let mut spec = AppSpec::without_init("prompts", size, ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-snap-prompts")
        .run();
}
