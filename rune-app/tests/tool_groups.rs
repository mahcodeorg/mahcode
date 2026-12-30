//! Headless Runtime tests for grouped quiet tool call cards.

mod support;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Runtime};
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

fn msg(id: &str, role: &str, content: &str, tool_calls: Value) -> Value {
    json!({
        "id": id,
        "role": role,
        "content": content,
        "tool_calls": tool_calls,
        "created_at": "2026-03-01T10:00:00Z"
    })
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
    mem: rune::clipboard::MemoryClipboard,
}

impl Harness {
    fn open(name: &str, messages: Value, size: (f32, f32)) -> Self {
        let source = write_fixtures(name, messages);
        let mem = rune::clipboard::memory();
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        rt.use_clipboard(&mem);
        let mut h = Self {
            rt,
            requests,
            source,
            mem,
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
            for f in folds {
                s.toggle_turn(&f);
            }
        });
        self.rt.frame(1.0 / 60.0);
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn a11y(&self) -> String {
        self.rt.a11y_json()
    }

    fn send_event(&mut self, event: Event) {
        let msg = ServerMessage::Event(event);
        self.rt.update(|s, _| s.live(Incoming::Messages(vec![msg])));
        self.rt.frame(1.0 / 60.0);
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        let steps = 6;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            self.rt
                .pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(to.0, to.1);
        self.rt.frame(1.0 / 60.0);
    }

    fn copy(&mut self) -> String {
        self.rt.key(KeyEvent {
            key: Key::Text("c".into()),
            mods: support::keys::primary_mods(),
        });
        self.rt.frame(1.0 / 60.0);
        self.mem.text().map(|t| t.to_string()).unwrap_or_default()
    }
}

fn two_commands() -> Value {
    json!([
        msg("u1", "user", "run checks", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([
                {"id": "c1", "tool_name": "shell", "arguments": {"command": "echo first"}, "result": "first_out"},
                {"id": "c2", "tool_name": "shell", "arguments": {"command": "echo second"}, "result": "second_out"}
            ]),
        ),
        msg("a2", "assistant", "Done.", json!([])),
    ])
}

#[test]
fn group_head_folds_reopens_and_opens_inner_line() {
    let mut h = Harness::open("group_fold", two_commands(), (1200.0, 800.0));
    h.open_all_turns();

    let a11y = h.a11y();
    assert!(
        a11y.contains("Ran 2 commands, Done, expanded"),
        "unexpected a11y: {a11y}"
    );
    assert!(h.rt.find("line-a1:c1").is_some(), "group starts open");
    assert!(h.rt.find("line-a1:c2").is_some(), "second call visible");

    // Click head to fold.
    h.rt.click("line-group:a1:c1");
    h.rt.frame(1.0 / 60.0);
    assert!(
        h.rt.find("line-a1:c1").is_none(),
        "folded hides inner lines"
    );
    assert!(
        h.rt.find("line-a1:c2").is_none(),
        "folded hides inner lines"
    );
    assert!(h.a11y().contains("Ran 2 commands, Done, collapsed"));

    // Click head again to reopen.
    h.rt.click("line-group:a1:c1");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.find("line-a1:c1").is_some(), "reopened shows lines");

    // Open an inner line and let the spring settle, then verify output is selectable.
    let closed = h.rect("a1:c1").expect("inner call rect");
    h.rt.click("line-a1:c1");
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
    }
    let opened = h.rect("a1:c1").expect("opened inner call rect");
    assert!(
        opened[3] > closed[3] + 30.0,
        "closed={closed:?} opened={opened:?}"
    );

    h.drag(
        (opened[0] + 8.0, opened[1] + 40.0),
        (opened[0] + opened[2] - 8.0, opened[1] + opened[3] - 4.0),
    );
    let copied = h.copy();
    assert!(
        copied.contains("first_out"),
        "expected output in selection, got: {copied:?}"
    );
}

#[test]
fn group_shows_failed_count() {
    let msgs = json!([
        msg("u1", "user", "run", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([
                {"id": "c1", "tool_name": "shell", "arguments": {"command": "echo ok"}, "result": "ok"},
                {"id": "c2", "tool_name": "shell", "arguments": {"command": "false"}, "result": "boom", "is_error": true}
            ]),
        ),
        msg("a2", "assistant", "Failed.", json!([])),
    ]);
    let mut h = Harness::open("group_failed", msgs, (1200.0, 800.0));
    h.open_all_turns();
    assert!(h.rect("line-group:a1:c1").is_some());
    let a11y = h.a11y();
    assert!(
        a11y.contains("1 failed"),
        "expected '1 failed' in a11y: {a11y}"
    );
}

#[test]
fn running_group_keeps_key_when_finished() {
    let msgs = json!([msg("u1", "user", "go", json!([]))]);
    let mut h = Harness::open("group_live", msgs, (1200.0, 800.0));

    h.send_event(Event::SessionStatusChanged {
        session_id: "s1".to_owned(),
        status: "running".to_owned(),
    });
    h.send_event(Event::ToolStarted {
        session_id: "s1".to_owned(),
        message_id: "a1".to_owned(),
        call_id: "c1".to_owned(),
        tool_name: "shell".to_owned(),
        arguments: Some(json!({"command": "echo 1"})),
    });
    h.send_event(Event::ToolStarted {
        session_id: "s1".to_owned(),
        message_id: "a1".to_owned(),
        call_id: "c2".to_owned(),
        tool_name: "shell".to_owned(),
        arguments: Some(json!({"command": "echo 2"})),
    });

    assert!(h.rect("line-group:a1:c1").is_some(), "live group head");
    let live_a11y = h.a11y();
    assert!(
        live_a11y.contains("Running 2 commands…") && live_a11y.contains("Running"),
        "expected Running in a11y: {live_a11y}"
    );

    h.send_event(Event::ToolCompleted {
        session_id: "s1".to_owned(),
        message_id: "a1".to_owned(),
        call_id: "c1".to_owned(),
        is_error: false,
        output: Some("1".to_owned()),
    });
    h.send_event(Event::ToolCompleted {
        session_id: "s1".to_owned(),
        message_id: "a1".to_owned(),
        call_id: "c2".to_owned(),
        is_error: false,
        output: Some("2".to_owned()),
    });
    assert!(
        h.rect("line-group:a1:c1").is_some(),
        "same group key after done"
    );
    let done_a11y = h.a11y();
    assert!(
        done_a11y.contains("Ran 2 commands, Done"),
        "expected Done in a11y: {done_a11y}"
    );
}

#[test]
fn group_does_not_overflow_at_360px() {
    let msgs = json!([
        msg("u1", "user", "run", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([
                {"id": "c1", "tool_name": "shell", "arguments": {"command": "echo a_very_long_command_line_that_must_truncate_cleanly_at_narrow_width"}, "result": "ok"},
                {"id": "c2", "tool_name": "read", "arguments": {"path": "/very/deep/nested/directory/structure/file_name.rs"}, "result": "ok"}
            ]),
        ),
        msg("a2", "assistant", "Done.", json!([])),
    ]);
    let mut h = Harness::open("group_360", msgs, (360.0, 800.0));
    h.open_all_turns();
    let r = h.rect("line-group:a1:c1").expect("group head at 360");
    assert!(
        r[0] >= 0.0 && r[0] + r[2] <= 360.5,
        "group overflows 360px: {r:?}"
    );
    // Open the first inner line and verify its opened block does not pass the group's right edge.
    // ("Copy" follows the command's line, so the line itself is narrower than the block.)
    let line_rect = r;
    h.rt.click("line-a1:c1");
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
    }
    let opened_rect = h.rect("a1:c1").expect("opened inner call at 360");
    assert!(
        opened_rect[0] + opened_rect[2] <= line_rect[0] + line_rect[2] + 0.5,
        "detail block passes row right edge: opened={opened_rect:?} line={line_rect:?}"
    );
}

#[test]
fn hovering_quiet_line_keeps_size_and_settles() {
    let mut h = Harness::open("group_hover", two_commands(), (1200.0, 800.0));
    h.open_all_turns();
    let before = h.rect("line-a1:c1").expect("quiet line rect");
    let cx = before[0] + before[2] * 0.5;
    let cy = before[1] + before[3] * 0.5;
    h.rt.pointer_move(cx, cy);
    h.rt.frame(1.0 / 60.0);
    let hovered = h.rect("line-a1:c1").expect("hovered quiet line rect");
    assert_eq!(hovered, before, "hovering must not shift or resize the row");
    h.rt.pointer_move(10.0, 10.0);
    h.rt.frame(1.0 / 60.0);
    let after = h.rect("line-a1:c1").expect("restored quiet line rect");
    assert_eq!(after, before, "leaving hover must settle to the same rect");
}

#[test]
fn live_turn_rows_height_never_shrinks() {
    let msgs = json!([msg("u1", "user", "check things", json!([]))]);
    let mut h = Harness::open("group_monotonic", msgs, (1200.0, 800.0));

    let settle = |h: &mut Harness| -> f32 {
        for _ in 0..30 {
            h.rt.frame(1.0 / 60.0);
        }
        h.rect("rows").expect("rows rect")[3]
    };

    h.send_event(Event::SessionStatusChanged {
        session_id: "s1".to_owned(),
        status: "running".to_owned(),
    });
    let mut max_h = settle(&mut h);

    let events = vec![
        (
            "text A",
            Event::TokenDelta {
                session_id: "s1".to_owned(),
                message_id: "a1".to_owned(),
                delta: "First I will inspect the files.".to_owned(),
            },
        ),
        (
            "call 1",
            Event::ToolStarted {
                session_id: "s1".to_owned(),
                message_id: "a1".to_owned(),
                call_id: "c1".to_owned(),
                tool_name: "shell".to_owned(),
                arguments: Some(json!({"command": "echo one"})),
            },
        ),
        (
            "result 1",
            Event::ToolCompleted {
                session_id: "s1".to_owned(),
                message_id: "a1".to_owned(),
                call_id: "c1".to_owned(),
                is_error: false,
                output: Some("one".to_owned()),
            },
        ),
        (
            "call 2",
            Event::ToolStarted {
                session_id: "s1".to_owned(),
                message_id: "a1".to_owned(),
                call_id: "c2".to_owned(),
                tool_name: "shell".to_owned(),
                arguments: Some(json!({"command": "echo two"})),
            },
        ),
        (
            "result 2",
            Event::ToolCompleted {
                session_id: "s1".to_owned(),
                message_id: "a1".to_owned(),
                call_id: "c2".to_owned(),
                is_error: false,
                output: Some("two".to_owned()),
            },
        ),
        (
            "text B",
            Event::TokenDelta {
                session_id: "s1".to_owned(),
                message_id: "a2".to_owned(),
                delta: "Now running one more check.".to_owned(),
            },
        ),
        (
            "call 3",
            Event::ToolStarted {
                session_id: "s1".to_owned(),
                message_id: "a2".to_owned(),
                call_id: "c3".to_owned(),
                tool_name: "shell".to_owned(),
                arguments: Some(json!({"command": "echo three"})),
            },
        ),
        (
            "result 3",
            Event::ToolCompleted {
                session_id: "s1".to_owned(),
                message_id: "a2".to_owned(),
                call_id: "c3".to_owned(),
                is_error: false,
                output: Some("three".to_owned()),
            },
        ),
        (
            "text C",
            Event::TokenDelta {
                session_id: "s1".to_owned(),
                message_id: "a3".to_owned(),
                delta: "Everything looks good.".to_owned(),
            },
        ),
    ];

    for (label, ev) in events {
        h.send_event(ev);
        let cur_h = settle(&mut h);
        assert!(
            cur_h >= max_h - 0.5,
            "rows shrank at '{label}': {max_h:.2} -> {cur_h:.2}"
        );
        max_h = max_h.max(cur_h);
    }
}
