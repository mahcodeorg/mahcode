use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, ChildKind, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

fn write_fixtures(name: &str, messages: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
}

impl Harness {
    fn open(name: &str, messages: Value, size: (f32, f32), text_scale: f32) -> Self {
        let source = write_fixtures(name, messages);
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, text_scale));
        let mut h = Self {
            rt,
            requests,
            source,
        };
        h.serve();
        h
    }

    fn serve(&mut self) {
        let asked: Vec<Request> = self.requests.try_iter().collect();
        for req in asked {
            if let Some(reply) = loader::fetch(&self.source, req) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.rt.frame(1.0 / 60.0);
    }

    fn open_all_turns(&mut self) {
        self.rt.update(|s, _| {
            let folds: Vec<String> = s
                .chats
                .get("s1")
                .map(|c| {
                    c.rows
                        .iter()
                        .filter_map(|r| match &r.kind {
                            RowKind::Turn {
                                fold, open: false, ..
                            } => Some(fold.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            for fold in folds {
                s.toggle_turn(&fold);
            }
        });
        self.rt.frame(1.0 / 60.0);
    }

    fn emit(&mut self, event: Event) {
        self.rt
            .update(|s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }

    fn text(&mut self) -> String {
        self.rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text.or(e.label))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

#[test]
fn subagent_row_states_summary_unfold_and_open() {
    let msgs = json!([
        {"id": "u1", "role": "user", "content": "Go", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "Done.",
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": [
                {
                    "id": "c-done",
                    "tool_name": "subagent",
                    "arguments": {"Role": "Reviewer", "prompt": "Check diff"},
                    "result": "ok",
                    "is_error": false,
                    "duration_ms": 64000,
                    "child_session_id": "kid-done"
                },
                {
                    "id": "c-fail",
                    "tool_name": "subagent",
                    "arguments": {"Role": "Tester", "prompt": "Run tests"},
                    "result": "boom",
                    "is_error": true,
                    "child_session_id": "kid-fail"
                },
                {
                    "id": "c-unk",
                    "tool_name": "subagent",
                    "arguments": {"Role": "Scout", "prompt": "Background"},
                    "result": r#"{"status":"spawned","mode":"background","child_session_id":"kid-unk"}"#,
                    "is_error": false
                },
                {
                    "id": "c-noid",
                    "tool_name": "subagent",
                    "arguments": {"Role": "Inline", "prompt": "No id yet"},
                    "result": "inline output",
                    "is_error": false
                }
            ]
        }
    ]);

    let mut h = Harness::open("subagents_rows_states", msgs, (1200.0, 800.0), 1.0);
    h.open_all_turns();

    // Must stay out of quiet ToolGroup.
    let has_group =
        h.rt.state
            .chats
            .get("s1")
            .unwrap()
            .rows
            .iter()
            .any(|r| matches!(r.kind, RowKind::ToolGroup { .. }));
    assert!(!has_group, "subagent rows must stay out of ToolGroup");

    let text = h.text();
    assert!(text.contains("Started worker"), "text: {text}");
    assert!(text.contains("Reviewer"), "text: {text}");
    assert!(text.contains("Done · 1m 04s"), "text: {text}");
    assert!(text.contains("Failed"), "text: {text}");
    assert!(text.contains("Status unknown"), "text: {text}");

    // Press Reviewer row -> opens child_stack.
    h.rt.click("tl-a1:c-done");
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.child_stack.len(), 1);
    assert_eq!(h.rt.state.child_stack[0].session_id, "kid-done");
    assert_eq!(h.rt.state.child_stack[0].kind, ChildKind::Subagent);
    h.rt.update(|s, tx| s.close_all_child_overlays(Some(tx)));
    h.rt.frame(1.0 / 60.0);

    // Without child id -> unfolds Arguments and Output.
    h.rt.click("tl-a1:c-noid");
    h.rt.frame(1.0 / 60.0);
    let after_unfold = h.text();
    assert!(
        after_unfold.contains("subagent arguments"),
        "text: {after_unfold}"
    );
    assert!(
        after_unfold.contains("inline output"),
        "text: {after_unfold}"
    );

    // With a summary -> ⌄ unfolds summary and ↗ opens.
    h.emit(Event::SubagentCompleted {
        parent_session_id: "s1".into(),
        child_session_id: "kid-done".into(),
        success: true,
        summary: Some("Found 2 issues".into()),
    });
    h.rt.click("tl-a1:c-done-toggle");
    h.rt.frame(1.0 / 60.0);
    assert!(h.text().contains("Found 2 issues"));
    h.rt.update(|s, _| s.child_stack.clear());
    h.rt.click("tl-a1:c-done-open");
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.child_stack.len(), 1);
    assert_eq!(h.rt.state.child_stack[0].session_id, "kid-done");
}

#[test]
fn attached_session_row_renders_and_opens() {
    let id = "38b0644a-126d-4342-9ded-0431a7dfc026";
    let output = json!({
        "id": id,
        "title": "Build API",
        "selected_model": "anthropic/claude-sonnet-4-5",
        "status": "idle"
    })
    .to_string();
    let msgs = json!([
        {"id": "u1", "role": "user", "content": "Spawn", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "",
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": [
                {
                    "id": "c-att",
                    "tool_name": "mcp__local-mahcode__create_session",
                    "arguments": {"title": "Build API", "model": "anthropic/claude-sonnet-4-5"},
                    "result": output,
                    "is_error": false
                },
                {
                    "id": "c-att2",
                    "tool_name": "create_session",
                    "arguments": {"title": "No ID"},
                    "result": "failed to create",
                    "is_error": true
                }
            ]
        }
    ]);

    let mut h = Harness::open("subagents_attached_row", msgs, (1200.0, 800.0), 1.0);
    h.open_all_turns();
    let text = h.text();
    assert!(text.contains("Build API"), "text: {text}");
    assert!(text.contains("Done"), "text: {text}");

    h.rt.click("tl-a1:c-att");
    h.rt.frame(1.0 / 60.0);
    assert_eq!(h.rt.state.child_stack.len(), 1);
    assert_eq!(h.rt.state.child_stack[0].session_id, id);
    assert_eq!(h.rt.state.child_stack[0].kind, ChildKind::Attached);
}

#[test]
fn phone_390_large_text_keeps_row_inside_bounds_and_40px_touch_target() {
    let msgs = json!([
        {"id": "u1", "role": "user", "content": "Go", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "Done.",
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": [
                {
                    "id": "c-long",
                    "tool_name": "subagent",
                    "arguments": {
                        "Role": "VeryLongSubagentRoleNameThatMustTruncateCleanly",
                        "prompt": "Very long task description that also must truncate cleanly on 390px"
                    },
                    "result": "ok",
                    "is_error": false,
                    "duration_ms": 12000,
                    "child_session_id": "kid-long"
                }
            ]
        }
    ]);

    let mut h = Harness::open("subagents_phone_large", msgs, (390.0, 844.0), 1.4);
    h.open_all_turns();

    let els = h.rt.elements();
    let row = els
        .iter()
        .find(|e| e.key.as_deref() == Some("tl-a1:c-long"))
        .expect("row element");
    assert!(
        row.rect[3] >= 40.0,
        "phone touch target must be >= 40px, got {}",
        row.rect[3]
    );
    assert!(
        row.rect[0] + row.rect[2] <= 390.5,
        "row painted outside 390px: {:?}",
        row.rect
    );
    let status = els
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("Done · 12s")))
        .expect("status meta");
    assert!(status.rect[2] > 0.0 && status.rect[0] + status.rect[2] <= 390.5);
}

#[test]
fn running_clock_ticks_only_while_running_row_is_visible() {
    let msgs = json!([
        {"id": "u1", "role": "user", "content": "Go", "created_at": "2026-03-01T10:00:00Z"},
        {
            "id": "a1",
            "role": "assistant",
            "content": "",
            "created_at": "2026-03-01T10:00:01Z",
            "tool_calls": [
                {
                    "id": "c-run",
                    "tool_name": "subagent",
                    "arguments": {"Role": "Runner", "prompt": "Working"},
                    "result": null,
                    "is_error": false
                }
            ]
        }
    ]);

    let mut h = Harness::open("subagents_clock_tick", msgs, (1200.0, 800.0), 1.0);
    h.open_all_turns();
    h.emit(Event::SubagentSpawned {
        parent_session_id: "s1".into(),
        child_session_id: "kid-run".into(),
        call_id: Some("c-run".into()),
        agent: "Runner".into(),
        model_id: None,
    });

    assert!(
        h.rt.state.has_running_clock(),
        "running visible subagent row should enable 1s clock"
    );

    let chat = h.rt.state.chats.get_mut("s1").unwrap();
    let visible = chat.visible_rows.replace(0..0);
    assert!(
        !h.rt.state.has_running_clock(),
        "an offscreen running row must not wake the clock"
    );
    h.rt.state.chats.get_mut("s1").unwrap().visible_rows = visible;

    h.rt.update(|s, _| s.active_page = mahcode_app::ui::ActivePage::Automations);
    assert!(
        !h.rt.state.has_running_clock(),
        "covered chat must stop its clock"
    );
    h.rt.update(|s, _| s.active_page = mahcode_app::ui::ActivePage::Memories);
    assert!(!h.rt.state.has_running_clock());
    h.rt.update(|s, _| {
        s.active_page = mahcode_app::ui::ActivePage::Chat;
        s.app_settings.open = true;
    });
    assert!(!h.rt.state.has_running_clock());
    h.rt.update(|s, _| s.app_settings.open = false);

    // Complete it and end the parent turn -> clock stops at rest.
    h.emit(Event::SubagentCompleted {
        parent_session_id: "s1".into(),
        child_session_id: "kid-run".into(),
        success: true,
        summary: None,
    });
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "idle".into(),
    });
    assert!(
        !h.rt.state.has_running_clock(),
        "completed subagent row should stop 1s clock"
    );
}
