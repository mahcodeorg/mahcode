//! Headless Runtime integration and speed tests for diff cards inside the transcript.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

fn write_fixtures(name: &str, messages: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": "s2", "name": "Helper", "icon": "icon:coffee",
         "color": "amber", "status": "idle"}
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
    fn open(name: &str, messages: Value, size: (f32, f32)) -> Self {
        let source = write_fixtures(name, messages);
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let spec = AppSpec::without_init("test", size, ui::view);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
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

    fn send_event(&mut self, event: Event) {
        let msg = ServerMessage::Event(event);
        self.rt.update(|s, _| s.live(Incoming::Messages(vec![msg])));
        self.rt.frame(1.0 / 60.0);
    }

    fn pump_bg_diffs(&mut self) {
        for _ in 0..150 {
            let landed = self.rt.state.diff_ui.cache.borrow_mut().drain();
            self.rt.frame(1.0 / 60.0);
            if landed {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn msg(id: &str, role: &str, content: &str, tool_calls: Value) -> Value {
    json!({
        "id": id,
        "role": role,
        "content": content,
        "created_at": "2026-12-20T10:00:00Z",
        "tool_calls": tool_calls,
    })
}

#[test]
fn renders_edit_write_patch_failed_prefixed_json_string_and_fallback_rows() {
    let multi_patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/b.md b/b.md\nnew file mode 100644\n--- /dev/null\n+++ b/b.md\n@@ -0,0 +1 @@\n+# hi\n";
    let msgs = json!([
        msg("m1", "user", "Update the demo files", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([
                {"id": "c-edit", "tool_name": "edit", "arguments": {"path": "src/a.ts", "old_string": "const x = 1;", "new_string": "const x = 2;"}, "result": "ok"},
                {"id": "c-write", "tool_name": "write", "arguments": {"path": "src/new.rs", "content": "fn hello() {}\n"}, "result": "ok"},
                {"id": "c-patch", "tool_name": "patch", "arguments": {"patch": multi_patch}, "result": "ok"},
                {"id": "c-prefixed", "tool_name": "mcp__fs__edit", "arguments": r#"{"path":"src/p.ts","old_string":"a","new_string":"b"}"#, "result": "ok"},
                {"id": "c-bad", "tool_name": "edit", "arguments": "not valid json", "result": "bad"},
                {"id": "c-fail", "tool_name": "edit", "arguments": {"path": "src/miss.rs", "old_string": "missing", "new_string": "found"}, "result": "old_string not found", "is_error": true}
            ])
        ),
        msg("m3", "assistant", "Done.", json!([])),
    ]);

    let mut h = Harness::open("diff_kinds", msgs, (960.0, 1400.0));
    h.rt.update(|s, _| {
        let folds: Vec<String> = s
            .chats
            .get("s1")
            .map(|c| {
                c.rows
                    .iter()
                    .filter_map(|r| match &r.kind {
                        mahcode_app::model::rows::RowKind::Turn { fold, .. } => Some(fold.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for f in folds {
            s.toggle_turn(&f);
        }
    });
    h.rt.frame(1.0 / 60.0);

    for id in ["c-edit", "c-write", "c-patch", "c-prefixed", "c-fail"] {
        assert!(
            h.rt.find(&format!("diff-{id}-head")).is_some(),
            "expected diff card for {id}"
        );
    }
    // Invalid JSON falls back to the plain disclosure row (no diff card).
    assert!(h.rt.find("diff-c-bad-head").is_none());

    // Pointer + keyboard toggle work inside the transcript on a diff card.
    h.rt.click("diff-c-edit-head");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.diff_ui.closed.contains("c-edit"));
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.diff_ui.closed.contains("c-edit"));
}

#[test]
fn live_running_to_done_reuses_prepared_diff_and_keeps_user_state() {
    let msgs = json!([msg("m1", "user", "Run live edit", json!([]))]);
    let mut h = Harness::open("diff_live", msgs, (960.0, 900.0));

    h.send_event(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "live-m1".into(),
        call_id: "live-1".into(),
        tool_name: "edit".into(),
        arguments: Some(json!({
            "path": "src/live.rs",
            "old_string": "let a = 1;",
            "new_string": "let a = 2;"
        })),
    });
    h.rt.update(|s, _| {
        let folds: Vec<String> = s
            .chats
            .get("s1")
            .map(|c| {
                c.rows
                    .iter()
                    .filter_map(|r| match &r.kind {
                        mahcode_app::model::rows::RowKind::Turn { fold, .. } => Some(fold.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for f in folds {
            s.toggle_turn(&f);
        }
    });
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.find("diff-live-1-head").is_some());
    let prepared_before = h.rt.state.diff_ui.prepared_count();
    assert_eq!(prepared_before, 1);

    // User closes the card and opens Raw while it is running.
    h.rt.click("diff-live-1-head");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.diff_ui.closed.contains("live-1"));

    // Live call finishes: NO re-preparation and card stays closed.
    h.send_event(Event::ToolCompleted {
        session_id: "s1".into(),
        message_id: "live-m1".into(),
        call_id: "live-1".into(),
        is_error: false,
        output: Some("Updated src/live.rs".into()),
    });
    assert_eq!(h.rt.state.diff_ui.prepared_count(), prepared_before);
    assert!(h.rt.state.diff_ui.closed.contains("live-1"));
}

#[test]
fn large_5000_line_write_prepares_on_background_thread_and_expands() {
    let content: String = (1..=5000)
        .map(|i| format!("let v_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");
    let msgs = json!([
        msg("m1", "user", "Generate huge file", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([
                {"id": "c-big", "tool_name": "write", "arguments": {"path": "src/big.js", "content": content}, "result": "ok"}
            ])
        ),
    ]);
    let mut h = Harness::open("diff_5000", msgs, (960.0, 900.0));
    h.rt.update(|s, _| {
        let folds: Vec<String> = s
            .chats
            .get("s1")
            .map(|c| {
                c.rows
                    .iter()
                    .filter_map(|r| match &r.kind {
                        mahcode_app::model::rows::RowKind::Turn { fold, .. } => Some(fold.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for f in folds {
            s.toggle_turn(&f);
        }
    });
    h.rt.frame(1.0 / 60.0);
    h.pump_bg_diffs();
    assert!(h.rt.find("diff-c-big-head").is_some());
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    for _ in 0..20 {
        if let Some((_, y)) = h.rt.find("diff-c-big-f0-more")
            && y > 40.0
            && y < 860.0
        {
            break;
        }
        h.rt.wheel(sx, sy, -300.0);
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.click("diff-c-big-f0-more");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.diff_ui.show_all.contains(&("c-big".into(), 0)));
    assert!(h.rt.find("diff-c-big-f0-more").is_none());
}

#[test]
fn failed_call_under_folded_turn_shows_as_failed_diff_card() {
    let msgs = json!([
        msg("m1", "user", "Do work", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([
                {"id": "c-ok", "tool_name": "read", "arguments": {"path": "a.rs"}, "result": "ok"},
                {"id": "c-err", "tool_name": "edit", "arguments": {"path": "src/fail.rs", "old_string": "a", "new_string": "b"}, "result": "not found", "is_error": true}
            ])
        ),
        msg("m3", "assistant", "Finished with one error.", json!([])),
    ]);
    let h = Harness::open("diff_folded_fail", msgs, (960.0, 900.0));
    // Under a finished (folded) turn, the failed edit card remains visible.
    assert!(h.rt.find("diff-c-err-head").is_some());
}

#[test]
fn bench_500_messages_with_100_diff_cards() {
    let mut items = Vec::with_capacity(500);
    for i in 0..500 {
        if i % 5 == 0 {
            let cid = format!("bench-c-{i}");
            items.push(msg(
                &format!("m{i:04}"),
                "assistant",
                "",
                json!([
                    {"id": cid, "tool_name": "edit", "arguments": {
                        "path": format!("src/mod_{i}.rs"),
                        "old_string": format!("pub fn step_{i}(x: i32) -> i32 {{\n    x + 1\n}}"),
                        "new_string": format!("pub fn step_{i}(x: i32) -> i32 {{\n    x + 2\n}}")
                    }, "result": "ok"}
                ]),
            ));
        } else if i % 2 == 0 {
            items.push(msg(
                &format!("m{i:04}"),
                "user",
                &format!("Request {i}"),
                json!([]),
            ));
        } else {
            items.push(msg(
                &format!("m{i:04}"),
                "assistant",
                &format!("Reply {i} with a short note."),
                json!([]),
            ));
        }
    }
    let t0 = Instant::now();
    let mut h = Harness::open("diff_500_bench", json!(items), (1200.0, 820.0));
    // Open every turn so all 100 diff cards are live inside the virtualized transcript.
    h.rt.update(|s, _| {
        let folds: Vec<String> = s
            .chats
            .get("s1")
            .map(|c| {
                c.rows
                    .iter()
                    .filter_map(|r| match &r.kind {
                        mahcode_app::model::rows::RowKind::Turn { fold, .. } => Some(fold.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for f in folds {
            s.toggle_turn(&f);
        }
    });
    h.rt.frame(1.0 / 60.0);
    let first_draw = t0.elapsed();

    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    let mut times = Vec::with_capacity(300);
    for i in 0..300 {
        let dy = if (i / 150) % 2 == 0 { 220.0 } else { -220.0 };
        h.rt.wheel(sx, sy, dy);
        let tf = Instant::now();
        h.rt.frame(1.0 / 60.0);
        times.push(tf.elapsed());
    }
    times.sort_unstable();
    let avg = times.iter().sum::<Duration>() / (times.len() as u32);
    let p95 = times[((times.len() as f64) * 0.95) as usize];
    println!(
        "500 msgs / 100 diffs: first_draw={:.2}ms avg={:.3}ms p95={:.3}ms prepared_count={}",
        first_draw.as_secs_f64() * 1000.0,
        avg.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0,
        h.rt.state.diff_ui.prepared_count()
    );
}
