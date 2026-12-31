use std::cell::Cell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Cx, El, Env};
use serde_json::{Value, json};

thread_local! {
    static VIEW_BUILDS: Cell<usize> = const { Cell::new(0) };
}

fn counted_view(s: &State, cx: &mut Cx<State>) -> El {
    VIEW_BUILDS.with(|count| count.set(count.get() + 1));
    ui::view(s, cx)
}

fn write_500_messages(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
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
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": if i == 249 {
                json!([{"id":"worker-call","tool_name":"subagent","child_session_id":"kid-stream"}])
            } else {
                json!([])
            }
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

    if let Source::Fixtures(dir) = &source {
        let body = std::fs::read_to_string(dir.join("m_s1.json")).unwrap();
        state.apply(ui::Reply::Messages {
            session_id: "s1".into(),
            before: None,
            page: mahcode_app::model::api::parse_messages(&body).map(|messages| {
                mahcode_app::model::types::Page {
                    messages,
                    has_more: false,
                }
            }),
        });
    }
    assert_eq!(state.chats["s1"].transcript.messages.len(), 500);

    let mut spec = AppSpec::without_init("perf", (1600.0, 900.0), counted_view);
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
                call_id: Some("worker-call".into()),
                agent: "Worker".into(),
                model_id: None,
            },
        )]));
    });
    rt.frame(1.0 / 60.0);
    let chat = &rt.state.chats["s1"];
    assert_eq!(
        chat.resolved_subagents["worker-call"].session_id.as_deref(),
        Some("kid-stream")
    );
    let rev_before = chat.revision;
    let views_before = VIEW_BUILDS.with(Cell::get);
    let mut redraws = 0;

    // Stream 50 events for the child while its log is closed.
    for i in 0..50 {
        let changed = rt.update_if(|s, _| {
            s.live_changed(Incoming::Messages(vec![ServerMessage::Event(
                Event::TokenDelta {
                    session_id: "kid-stream".into(),
                    message_id: "km1".into(),
                    delta: format!("tok-{i} "),
                },
            )]))
        });
        redraws += usize::from(changed || rt.wake_deadline().is_some_and(|due| due <= rt.clock()));
    }
    rt.frame(1.0 / 60.0);

    assert_eq!(redraws, 0, "closed child deltas must request no frames");
    assert_eq!(
        VIEW_BUILDS.with(Cell::get),
        views_before,
        "no view or layout rebuild"
    );
    let rev_after = rt.state.chats.get("s1").unwrap().revision;
    assert_eq!(
        rev_before, rev_after,
        "streaming a closed child must never rebuild parent chat (before={rev_before}, after={rev_after})"
    );
    assert_eq!(rt.state.child_log.events_for("kid-stream").len(), 50);
}
