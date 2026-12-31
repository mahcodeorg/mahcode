use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env};
use serde_json::{Value, json};

fn write_500_messages(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "running"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let mut msgs = Vec::with_capacity(500);
    for i in 0..250 {
        msgs.push(json!({
            "id": format!("u{i}"),
            "role": "user",
            "content": format!("Prompt {i}"),
            "created_at": "2026-03-01T10:00:00Z"
        }));
        msgs.push(json!({
            "id": format!("a{i}"),
            "role": "assistant",
            "content": format!("Answer {i}"),
            "created_at": "2026-03-01T10:00:01Z"
        }));
    }
    std::fs::write(dir.join("m_s1.json"), Value::Array(msgs).to_string()).unwrap();
    Source::Fixtures(dir)
}

#[test]
fn streaming_closed_child_does_not_rebuild_parent_chat() {
    let source = write_500_messages("subagents_perf_500");
    let (tx, requests): (_, Receiver<Request>) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);

    let mut spec = AppSpec::without_init("perf", (1600.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1600.0, 900.0), Env::new(true, 1.0));
    for req in requests.try_iter() {
        if let Some(reply) = loader::fetch(&source, req) {
            rt.update(|s, _| s.apply(reply));
        }
    }
    rt.frame(1.0 / 60.0);

    // Spawn child, then record parent revision.
    rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SubagentSpawned {
                parent_session_id: "s1".into(),
                child_session_id: "kid-stream".into(),
                call_id: None,
                agent: "Worker".into(),
                model_id: None,
            },
        )]));
    });
    rt.frame(1.0 / 60.0);
    let rev_before = rt.state.chats.get("s1").unwrap().revision;

    // Stream 50 events for the child while its log is closed.
    for i in 0..50 {
        rt.update(|s, _| {
            s.live(Incoming::Messages(vec![ServerMessage::Event(
                Event::TokenDelta {
                    session_id: "kid-stream".into(),
                    message_id: "km1".into(),
                    delta: format!("tok-{i} "),
                },
            )]));
        });
    }
    rt.frame(1.0 / 60.0);

    let rev_after = rt.state.chats.get("s1").unwrap().revision;
    assert_eq!(
        rev_before, rev_after,
        "streaming a closed child must never rebuild parent chat (before={rev_before}, after={rev_after})"
    );
    assert_eq!(rt.state.child_log.events_for("kid-stream").len(), 50);
}
