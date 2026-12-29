//! Headless Runtime integration and speed tests for diff cards inside the transcript.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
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
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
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

    /// Single shared helper to expand every folded turn in chat `s1` (idempotent).
    fn open_all_turns(&mut self) {
        let mut changed = false;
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
                changed = true;
            }
        });
        if changed {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn send_event(&mut self, event: Event) {
        let msg = ServerMessage::Event(event);
        self.rt.update(|s, _| s.live(Incoming::Messages(vec![msg])));
        self.rt.frame(1.0 / 60.0);
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn flush_diffs(&mut self) {
        self.rt
            .update(|s, _| s.diff_ui.cache.borrow_mut().flush_for_tests());
        self.rt.frame(1.0 / 60.0);
    }

    fn wait_bg_diffs(&mut self) -> Duration {
        let mut max_frame = Duration::ZERO;
        for _ in 0..200 {
            let t0 = Instant::now();
            let landed = self.rt.state.diff_ui.cache.borrow_mut().drain();
            self.rt.frame(1.0 / 60.0);
            max_frame = max_frame.max(t0.elapsed());
            if landed {
                return max_frame;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        max_frame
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
    let multi_patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ a/a.rs\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/b.md b/b.md\nnew file mode 100644\n--- /dev/null\n+++ b/b.md\n@@ -0,0 +1 @@\n+# hi\n";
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
                {"id": "c-fail", "tool_name": "edit", "arguments": {"path": "src/miss.rs", "old_string": "missing", "new_string": "found"}, "result": "old_string not found", "is_error": true},
                {"id": "c-nores", "tool_name": "edit", "arguments": {"path": "src/nores.rs", "old_string": "x", "new_string": "y"}}
            ])
        ),
        msg("m3", "assistant", "Done.", json!([])),
    ]);

    let mut h = Harness::open("diff_kinds", msgs, (960.0, 1400.0));
    h.open_all_turns();
    h.flush_diffs();

    for id in [
        "c-edit",
        "c-write",
        "c-patch",
        "c-prefixed",
        "c-fail",
        "c-nores",
    ] {
        assert!(
            h.rt.find(&format!("diff-{id}-head")).is_some(),
            "expected diff card for {id}"
        );
    }
    assert!(h.rt.find("diff-c-bad-head").is_none());

    // Close card -> body stays mounted while animating, then disappears after settle.
    h.rt.click("diff-c-edit-head");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.diff_ui.closed.contains("c-edit"));
    assert!(h.rt.state.diff_ui.animating.contains_key("c-edit"));
    assert!(h.rt.find("diff-c-edit-body").is_some());

    // After settle time, poll settles on the first call after deadline and stops on the next.
    let mut keep_going = true;
    h.rt.update(|s, _| {
        s.diff_ui.poll(1.0); // starts deadline at 1.42
        s.diff_ui.poll(2.0); // settles & clears animating (returns true so view unmounts)
        keep_going = s.diff_ui.poll(2.1); // idle now
    });
    assert!(
        !keep_going,
        "poll should stop requesting frames after settle"
    );
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.find("diff-c-edit-body").is_none());

    // Reopen via keyboard Enter.
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    assert!(!h.rt.state.diff_ui.closed.contains("c-edit"));
}

#[test]
fn sixty_unchanged_frames_do_zero_hashing_and_zero_preparation() {
    let msgs = json!([
        msg("m1", "user", "Edit file", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([
                {"id": "c-hash", "tool_name": "edit", "arguments": {"path": "src/a.rs", "old_string": "let a = 1;", "new_string": "let a = 2;"}, "result": "ok"}
            ])
        ),
    ]);
    let mut h = Harness::open("diff_no_rehash", msgs, (960.0, 900.0));
    h.open_all_turns();
    h.flush_diffs();
    let hashes = h.rt.state.diff_ui.hash_count();
    let preps = h.rt.state.diff_ui.prepared_count();
    for _ in 0..60 {
        h.rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        h.rt.state.diff_ui.hash_count(),
        hashes,
        "no hashing on idle frames"
    );
    assert_eq!(
        h.rt.state.diff_ui.prepared_count(),
        preps,
        "no prep on idle frames"
    );
}

#[test]
fn ordinary_tools_do_not_evict_cached_diffs() {
    let mut calls = Vec::new();
    for i in 0..10 {
        calls.push(json!({
            "id": format!("d-{i}"),
            "tool_name": "edit",
            "arguments": {"path": format!("src/f{i}.rs"), "old_string": "a", "new_string": "b"},
            "result": "ok"
        }));
    }
    for i in 0..200 {
        calls.push(json!({
            "id": format!("sh-{i}"),
            "tool_name": "shell",
            "arguments": {"command": format!("echo {i}")},
            "result": format!("{i}")
        }));
    }
    let msgs = json!([
        msg("m1", "user", "Run many commands", json!([])),
        msg("m2", "assistant", "", json!(calls)),
    ]);
    let mut h = Harness::open("diff_cache_isolation", msgs, (960.0, 900.0));
    h.open_all_turns();
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    for _ in 0..60 {
        h.rt.wheel(sx, sy, -400.0);
        h.rt.frame(1.0 / 60.0);
    }
    for _ in 0..60 {
        h.rt.wheel(sx, sy, 400.0);
        h.rt.frame(1.0 / 60.0);
    }
    h.flush_diffs();
    assert_eq!(h.rt.state.diff_ui.prepared_count(), 10);
}

#[test]
fn live_running_to_done_and_stored_replacement_keep_state() {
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
    h.open_all_turns();
    h.flush_diffs();
    assert!(h.rt.find("diff-live-1-head").is_some());
    let prepared_before = h.rt.state.diff_ui.prepared_count();
    assert_eq!(prepared_before, 1);

    h.rt.click("diff-live-1-raw");
    h.rt.frame(1.0 / 60.0);
    h.rt.click("diff-live-1-head");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.diff_ui.closed.contains("live-1"));
    assert!(h.rt.state.diff_ui.raw_open.contains("live-1"));

    h.send_event(Event::ToolCompleted {
        session_id: "s1".into(),
        message_id: "live-m1".into(),
        call_id: "live-1".into(),
        is_error: false,
        output: Some("Updated src/live.rs".into()),
    });
    h.flush_diffs();
    assert_eq!(h.rt.state.diff_ui.prepared_count(), prepared_before);
    assert!(h.rt.state.diff_ui.closed.contains("live-1"));
    assert!(h.rt.state.diff_ui.raw_open.contains("live-1"));
}

#[test]
fn large_5000_line_write_wakes_once_and_keeps_drain_fast() {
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
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = Arc::clone(&wakes);
    let mut h = Harness::open("diff_5000", msgs, (960.0, 900.0));
    h.rt.update(|s, _| {
        s.diff_ui.connect_wake(move || {
            w.fetch_add(1, Ordering::SeqCst);
        })
    });
    h.open_all_turns();
    let max_frame = h.wait_bg_diffs();
    assert_eq!(
        wakes.load(Ordering::SeqCst),
        1,
        "wake must fire exactly once"
    );
    assert!(
        max_frame.as_secs_f64() * 1000.0 < 8.0,
        "drain+frame took {:.2}ms (limit 8ms)",
        max_frame.as_secs_f64() * 1000.0
    );
    assert!(h.rt.find("diff-c-big-head").is_some());
}

#[test]
fn stale_incomplete_and_changed_args_update_diff_card() {
    let msgs = json!([msg("m1", "user", "Edit live", json!([]))]);
    let mut h = Harness::open("diff_stale_args", msgs, (960.0, 900.0));

    // Incomplete arguments: stays a plain row (no diff card).
    h.send_event(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "m-live".into(),
        call_id: "c-stale".into(),
        tool_name: "edit".into(),
        arguments: Some(json!({"path": "src/a.rs"})),
    });
    h.open_all_turns();
    h.flush_diffs();
    assert!(h.rt.find("diff-c-stale-head").is_none());

    // Complete arguments arrive later on the same call_id: diff card appears.
    h.send_event(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "m-live".into(),
        call_id: "c-stale".into(),
        tool_name: "edit".into(),
        arguments: Some(json!({
            "path": "src/a.rs",
            "old_string": "let a = 1;",
            "new_string": "let a = 2;"
        })),
    });
    h.flush_diffs();
    assert!(h.rt.find("diff-c-stale-head").is_some());
    let preps_after_first = h.rt.state.diff_ui.prepared_count();
    let stats_v1 = h.rt.state.diff_ui.cache.borrow().cached_stats("c-stale");
    assert_eq!(stats_v1.map(|s| (s.added, s.removed)), Some((1, 1)));

    // Changed arguments via stored replacement: new diff shows.
    let stored = mahcode_app::model::types::Page {
        messages: vec![
            serde_json::from_value(msg("m1", "user", "Edit live", json!([]))).unwrap(),
            serde_json::from_value(msg(
                "m-live",
                "assistant",
                "",
                json!([{
                    "id": "c-stale",
                    "tool_name": "edit",
                    "arguments": {
                        "path": "src/a.rs",
                        "old_string": "let a = 1;",
                        "new_string": "let a = 2;\nlet b = 3;\nlet c = 4;"
                    },
                    "result": "ok"
                }]),
            ))
            .unwrap(),
        ],
        has_more: false,
    };
    h.rt.update(|s, _| {
        s.apply(mahcode_app::ui::Reply::Messages {
            session_id: "s1".into(),
            before: None,
            page: Ok(stored),
        });
    });
    h.rt.frame(1.0 / 60.0);
    h.flush_diffs();
    assert!(h.rt.state.diff_ui.prepared_count() > preps_after_first);
    let stats_v2 = h.rt.state.diff_ui.cache.borrow().cached_stats("c-stale");
    assert_eq!(stats_v2.map(|s| (s.added, s.removed)), Some((3, 1)));
}

#[test]
fn animation_clock_starts_on_first_poll_after_idle_gap() {
    let body_text: String = (1..=20)
        .map(|i| format!("pub fn line_{i}() -> usize {{ {i} }}"))
        .collect::<Vec<_>>()
        .join("\n");
    let msgs = json!([
        msg("m1", "user", "Write file", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([
                {"id": "c-anim", "tool_name": "write", "arguments": {"path": "src/anim.rs", "content": body_text}, "result": "ok"}
            ])
        ),
    ]);
    let mut h = Harness::open("diff_anim_idle", msgs, (960.0, 900.0));
    h.open_all_turns();
    h.flush_diffs();
    let full_h = h.rect("diff-c-anim-body").expect("open body rect")[3];
    assert!(full_h > 100.0, "expected tall body, got {full_h}");

    // Simulate a 30-second idle gap before clicking close.
    h.rt.update(|s, _| {
        s.diff_ui.poll(30.0);
    });
    h.rt.click("diff-c-anim-head");
    let mut seen_mid_close = false;
    for _ in 0..35 {
        h.rt.frame(1.0 / 60.0);
        if let Some(r) = h.rect("diff-c-anim-body")
            && r[3] > 1.0
            && r[3] < full_h - 1.0
        {
            seen_mid_close = true;
        }
    }
    assert!(
        seen_mid_close,
        "closing should pass through intermediate heights"
    );
    assert!(
        h.rt.find("diff-c-anim-body").is_none(),
        "body should be unmounted after closing settles"
    );
    assert!(
        h.rt.state.diff_ui.animating.is_empty(),
        "no more animation frames should be requested after settle"
    );

    // Simulate another 30-second idle gap before reopening.
    h.rt.update(|s, _| {
        s.diff_ui.poll(60.0);
    });
    h.rt.click("diff-c-anim-head");
    let mut seen_mid_open = false;
    for _ in 0..35 {
        h.rt.frame(1.0 / 60.0);
        if let Some(r) = h.rect("diff-c-anim-body")
            && r[3] > 1.0
            && r[3] < full_h - 1.0
        {
            seen_mid_open = true;
        }
    }
    assert!(
        seen_mid_open,
        "opening should pass through intermediate heights"
    );
    assert!(
        h.rt.state.diff_ui.animating.is_empty(),
        "no more animation frames should be requested after open settles"
    );
}

#[test]
fn reduced_motion_toggles_card_with_no_animation() {
    let msgs = json!([
        msg("m1", "user", "Edit file", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([
                {"id": "c-rm", "tool_name": "edit", "arguments": {"path": "src/rm.rs", "old_string": "a", "new_string": "b"}, "result": "ok"}
            ])
        ),
    ]);
    let mut h = Harness::open("diff_reduced_motion", msgs, (960.0, 900.0));
    h.rt.set_system_reduced_motion(true);
    h.open_all_turns();
    h.flush_diffs();
    assert!(h.rt.find("diff-c-rm-body").is_some());

    h.rt.click("diff-c-rm-head");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.diff_ui.closed.contains("c-rm"));
    assert!(
        h.rt.state.diff_ui.animating.is_empty(),
        "reduced motion must not start animation"
    );
    assert!(
        h.rt.find("diff-c-rm-body").is_none(),
        "reduced motion must unmount body immediately on close"
    );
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
    let mut h = Harness::open("diff_folded_fail", msgs, (960.0, 900.0));
    h.flush_diffs();
    assert!(h.rt.find("diff-c-err-head").is_some());
}

fn vm_rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0)
}

fn run_500_bench(name: &str, disabled: bool) {
    use std::collections::HashSet;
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
    let rss_before = vm_rss_kb();
    let t0 = Instant::now();
    let mut h = Harness::open(name, json!(items), (1200.0, 820.0));
    h.rt.update(|s, _| s.diff_ui.disabled = disabled);
    h.open_all_turns();
    let first_draw = t0.elapsed();

    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    let mut times = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    let record_seen = |rt: &mut Runtime<State>, seen: &mut HashSet<usize>| {
        for i in (0..500).step_by(5) {
            if seen.contains(&i) {
                continue;
            }
            let found = if disabled {
                rt.find(&format!("line-m{i:04}:bench-c-{i}")).is_some()
            } else {
                rt.find(&format!("diff-bench-c-{i}-head")).is_some()
            };
            if found {
                seen.insert(i);
            }
        }
    };

    // Scroll up until the oldest message is loaded and on screen (or max steps).
    let mut reached_top = false;
    for _ in 0..800 {
        h.serve();
        h.open_all_turns();
        record_seen(&mut h.rt, &mut seen);
        let has_m0 = h.rt.state.chats.get("s1").is_some_and(|c| {
            c.transcript
                .messages
                .first()
                .is_some_and(|m| m.id == "m0000")
        });
        if has_m0 && seen.contains(&0) {
            reached_top = true;
            break;
        }
        h.rt.wheel(sx, sy, 300.0);
        let tf = Instant::now();
        h.rt.frame(1.0 / 60.0);
        times.push(tf.elapsed());
    }
    record_seen(&mut h.rt, &mut seen);
    // Scroll back down to the bottom.
    for _ in 0..400 {
        h.serve();
        record_seen(&mut h.rt, &mut seen);
        let at_bottom = h.rt.state.chats.get("s1").is_some_and(|c| c.at_bottom);
        if at_bottom && seen.len() == 100 {
            break;
        }
        h.rt.wheel(sx, sy, -500.0);
        let tf = Instant::now();
        h.rt.frame(1.0 / 60.0);
        times.push(tf.elapsed());
    }
    record_seen(&mut h.rt, &mut seen);
    let rss_after = vm_rss_kb();
    times.sort_unstable();
    let avg = times.iter().sum::<Duration>() / (times.len().max(1) as u32);
    let p95 =
        times[((times.len() as f64) * 0.95).min((times.len().saturating_sub(1)) as f64) as usize];
    let max = *times.last().unwrap_or(&Duration::ZERO);
    let mode = if disabled { "plain rows" } else { "diff cards" };
    println!(
        "500 msgs / 100 diffs [{mode}]: first_draw={:.2}ms avg={:.3}ms p95={:.3}ms max={:.3}ms frames={} seen={}/100 top={reached_top} prepared={} rss={}KB->{}KB (+{}KB)",
        first_draw.as_secs_f64() * 1000.0,
        avg.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0,
        max.as_secs_f64() * 1000.0,
        times.len(),
        seen.len(),
        h.rt.state.diff_ui.prepared_count(),
        rss_before,
        rss_after,
        rss_after.saturating_sub(rss_before),
    );
    if !disabled {
        assert_eq!(
            seen.len(),
            100,
            "all 100 diff call ids must appear on screen"
        );
    }
}

#[test]
fn bench_500_messages_with_100_diff_cards_full_scroll() {
    run_500_bench("diff_500_bench_cards", false);
    run_500_bench("diff_500_bench_plain", true);
}
