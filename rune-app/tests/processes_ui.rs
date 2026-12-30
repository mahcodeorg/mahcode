//! UI tests for the background processes overview section, log viewer, kill flow, and chips.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::api_processes::ProcessLogResponse;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1500.0, 900.0);
const PHONE: (f32, f32) = (390.0, 760.0);

#[allow(clippy::too_many_arguments)]
fn proc_json(
    id: &str,
    command: &str,
    status: &str,
    exit_code: Option<i64>,
    started_at: &str,
    ended_at: Option<&str>,
    killable: bool,
    tool_call_id: Option<&str>,
) -> Value {
    json!({
        "id": id,
        "session_id": "s1",
        "engine": if killable { "native" } else { "antigravity" },
        "command": command,
        "cwd": "/work/app",
        "status": status,
        "exit_code": exit_code,
        "pid": 4242,
        "started_at": started_at,
        "ended_at": ended_at,
        "log_path": format!("/data/processes/{id}.log"),
        "killable": killable,
        "detached": false,
        "tool_call_id": tool_call_id,
    })
}

fn fixtures(name: &str, processes: Value, messages: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([{
            "id": "b1",
            "session_id": "s1",
            "name": "Builder",
            "description": "Runs tests and dev servers.",
            "icon": "avatar:201",
            "status": "idle",
            "selected_model": "openai/gpt-5",
            "context_tokens": 12000,
            "auto_compact_tokens": 100000
        }]),
    );
    write("m_s1.json", messages);
    write("processes_s1.json", processes);
    Source::Fixtures(dir)
}

fn simple_messages() -> Value {
    json!([
        {"id": "m1", "role": "user", "content": "Run the checks", "created_at": "2026-12-29T20:00:00Z"},
        {
            "id": "m2",
            "role": "assistant",
            "content": "",
            "created_at": "2026-12-29T20:00:05Z",
            "tool_calls": [{
                "id": "c_run",
                "tool_name": "shell",
                "arguments": {"command": "cargo test --workspace"},
                "result": "started in background",
                "is_error": false
            }]
        }
    ])
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
    size: (f32, f32),
}

impl Harness {
    fn new(name: &str, size: (f32, f32), processes: Value, messages: Value) -> Self {
        let source = fixtures(name, processes, messages);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.online = true;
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
            size,
        };
        h.rt.state.set_focused(true);
        h.settle();
        h
    }

    fn settle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn drain_and_serve(&mut self) {
        let reqs: Vec<_> = self.requests.try_iter().collect();
        for req in reqs {
            if let Some(reply) = loader::fetch(&self.source, req) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.settle();
    }

    fn emit(&mut self, event: Event) -> bool {
        let mut changed = false;
        self.rt.update(|s, _| {
            changed = s.live_changed(Incoming::Messages(vec![ServerMessage::Event(event)]));
        });
        changed
    }

    fn press(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    fn press_key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    fn a11y_text(&self) -> String {
        self.rt.a11y_json()
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn advance(&mut self, secs: f64) {
        let steps = (secs * 60.0).ceil() as usize;
        for _ in 0..steps.max(1) {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn write_log(&self, id: &str, text: &str, truncated: bool) {
        if let Source::Fixtures(dir) = &self.source {
            let body = json!({ "text": text, "truncated": truncated });
            std::fs::write(dir.join(format!("process_log_{id}.json")), body.to_string()).unwrap();
        }
    }
}

#[test]
fn empty_hides_section_and_non_empty_starts_closed_with_counts() {
    let h_empty = Harness::new("proc_empty", WIDE, json!([]), simple_messages());
    assert!(h_empty.rect("section-processes").is_none());

    let procs = json!([
        proc_json(
            "bp_run",
            "cargo watch",
            "running",
            None,
            "2026-12-29T20:00:00Z",
            None,
            true,
            None
        ),
        proc_json(
            "bp_fail",
            "npm test",
            "exited",
            Some(1),
            "2026-12-29T19:50:00Z",
            Some("2026-12-29T19:51:00Z"),
            false,
            None
        ),
    ]);
    let mut h = Harness::new("proc_counts", WIDE, procs, simple_messages());
    assert!(h.rect("section-processes").is_some());
    let text = h.a11y_text();
    assert!(text.contains("BACKGROUND PROCESSES"));
    assert!(text.contains("1 running"));
    assert!(!h.rt.state.overview.is_open("processes"));

    h.press("section-processes-head");
    assert!(h.rt.state.overview.is_open("processes"));
    assert!(h.rect("proc-row-bp_run").is_some());
    assert!(h.rect("proc-row-bp_fail").is_some());
}

#[test]
fn seven_processes_cap_at_five_then_see_all() {
    let procs: Vec<Value> = (0..7)
        .map(|i| {
            proc_json(
                &format!("bp_{i}"),
                &format!("task-{i}"),
                "exited",
                Some(0),
                &format!("2026-12-29T20:0{i}:00Z"),
                Some(&format!("2026-12-29T20:0{i}:30Z")),
                true,
                None,
            )
        })
        .collect();
    let mut h = Harness::new("proc_seven", WIDE, Value::Array(procs), simple_messages());
    h.press("section-processes-head");
    assert!(h.a11y_text().contains("See all (7)"));
    assert!(h.rect("proc-row-bp_6").is_some());
    assert!(h.rect("proc-row-bp_2").is_some());
    assert!(h.rect("proc-row-bp_0").is_none());

    h.press("processes-all");
    assert!(h.a11y_text().contains("Show less"));
    assert!(h.rect("proc-row-bp_0").is_some());
}

#[test]
fn process_output_updates_row_without_bumping_revision_or_redrawing_when_closed() {
    let procs = json!([proc_json(
        "bp_1",
        "cargo build",
        "running",
        None,
        "2026-12-29T20:00:00Z",
        None,
        true,
        None
    )]);
    let mut h = Harness::new("proc_output", WIDE, procs, simple_messages());
    let rev_before = h.rt.state.chats["s1"].revision;
    let commits_before = h.rt.present_view_commits();

    let changed = h.emit(Event::ProcessOutput {
        session_id: "s1".into(),
        process_id: "bp_1".into(),
        tail: "Compiling crate\n\x1b[32mFinished\x1b[0m\n".into(),
    });
    assert!(!changed, "closed section must not report changed");
    assert_eq!(h.rt.state.chats["s1"].revision, rev_before);
    assert_eq!(h.rt.present_view_commits(), commits_before);

    h.press("section-processes-head");
    assert!(h.a11y_text().contains("Finished"));
}

#[test]
fn finished_event_updates_meta_and_stale_running_does_not_revert() {
    let procs = json!([proc_json(
        "bp_1",
        "cargo test",
        "running",
        None,
        "2026-12-29T20:00:00Z",
        None,
        true,
        None
    )]);
    let mut h = Harness::new("proc_finish", WIDE, procs, simple_messages());
    h.press("section-processes-head");

    h.emit(Event::ProcessFinished {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp_1".into(),
            session_id: "s1".into(),
            engine: "native".into(),
            command: "cargo test".into(),
            status: "exited".into(),
            exit_code: Some(1),
            started_at: "2026-12-29T20:00:00Z".into(),
            ended_at: Some("2026-12-29T20:00:41Z".into()),
            ..Default::default()
        },
    });
    h.settle();
    assert!(h.a11y_text().contains("exit 1 · 41s"));

    h.rt.update(|s, _| {
        s.apply(Reply::Processes {
            session_id: "s1".into(),
            processes: Ok(vec![BackgroundProcessWire {
                id: "bp_1".into(),
                session_id: "s1".into(),
                command: "cargo test".into(),
                status: "running".into(),
                started_at: "2026-12-29T20:00:00Z".into(),
                ..Default::default()
            }]),
        });
    });
    h.settle();
    assert!(h.a11y_text().contains("exit 1 · 41s"));
}

#[test]
fn row_opens_log_viewer_and_escape_closes_restoring_focus() {
    let procs = json!([proc_json(
        "bp_1",
        "npm run dev",
        "running",
        None,
        "2026-12-29T20:00:00Z",
        None,
        true,
        None
    )]);
    let mut h = Harness::new("proc_viewer", WIDE, procs, simple_messages());
    h.write_log("bp_1", "server listening on 3000\n", false);

    h.press("section-processes-head");
    h.press("proc-row-bp_1");
    h.drain_and_serve();
    assert!(h.rt.state.process_log.is_some());
    assert!(h.a11y_text().contains("server listening on 3000"));

    h.press_key(Key::Escape);
    assert!(h.rt.state.process_log.is_none());
}

#[test]
fn five_tails_within_a_second_trigger_one_more_log_request_after_second() {
    let procs = json!([proc_json(
        "bp_1",
        "cargo test",
        "running",
        None,
        "2026-12-29T20:00:00Z",
        None,
        true,
        None
    )]);
    let mut h = Harness::new("proc_throttle", WIDE, procs, simple_messages());
    h.write_log("bp_1", "initial\n", false);

    h.press("section-processes-head");
    h.rt.click("proc-row-bp_1");
    h.rt.frame(1.0 / 60.0);
    for req in h.requests.try_iter().collect::<Vec<_>>() {
        if let Some(reply) = loader::fetch(&h.source, req) {
            h.rt.update(|s, _| s.apply(reply));
        }
    }
    h.rt.frame(1.0 / 60.0);
    let _ = h.requests.try_iter().count();

    for i in 0..5 {
        h.emit(Event::ProcessOutput {
            session_id: "s1".into(),
            process_id: "bp_1".into(),
            tail: format!("line {i}\n"),
        });
    }
    h.advance(0.2);
    assert_eq!(
        h.requests
            .try_iter()
            .filter(|r| matches!(r, Request::ProcessLog { .. }))
            .count(),
        0,
        "must not refetch before 1s elapsed"
    );

    h.advance(1.1);
    let log_reqs = h
        .requests
        .try_iter()
        .filter(|r| matches!(r, Request::ProcessLog { .. }))
        .count();
    assert_eq!(
        log_reqs, 1,
        "expected exactly one throttled refetch after 1s"
    );
}

#[test]
fn stick_bottom_releases_when_scrolled_up_and_follows_at_bottom() {
    let procs = json!([proc_json(
        "bp_1",
        "yes",
        "running",
        None,
        "2026-12-29T20:00:00Z",
        None,
        true,
        None
    )]);
    let mut h = Harness::new("proc_stick", WIDE, procs, simple_messages());
    let long_log: String = (0..120).map(|i| format!("line {i}\n")).collect();
    h.write_log("bp_1", &long_log, false);

    h.press("section-processes-head");
    h.press("proc-row-bp_1");
    h.drain_and_serve();
    assert!(h.rt.state.process_log.as_ref().unwrap().stick_bottom);

    let scroll_rect = h.rect("process-log-scroll").expect("log scroll rect");
    h.rt.wheel(scroll_rect[0] + 20.0, scroll_rect[1] + 40.0, 400.0);
    h.settle();
    assert!(!h.rt.state.process_log.as_ref().unwrap().stick_bottom);

    let longer_log: String = (0..160).map(|i| format!("line {i}\n")).collect();
    h.rt.update(|s, _| {
        s.apply(Reply::ProcessLog {
            process_id: "bp_1".into(),
            result: Ok(ProcessLogResponse {
                text: longer_log,
                truncated: false,
            }),
        });
    });
    h.settle();
    assert!(!h.rt.state.process_log.as_ref().unwrap().stick_bottom);
}

#[test]
fn kill_button_visibility_confirm_cancel_and_error() {
    let procs = json!([
        proc_json(
            "bp_kill",
            "sleep 60",
            "running",
            None,
            "2026-12-29T20:00:00Z",
            None,
            true,
            None
        ),
        proc_json(
            "bp_ext",
            "ext task",
            "running",
            None,
            "2026-12-29T20:00:01Z",
            None,
            false,
            None
        ),
    ]);
    let mut h = Harness::new("proc_kill", WIDE, procs, simple_messages());
    h.press("section-processes-head");

    h.press("proc-row-bp_ext");
    h.drain_and_serve();
    assert!(h.rect("process-log-kill").is_none());
    h.press_key(Key::Escape);

    h.press("proc-row-bp_kill");
    h.drain_and_serve();
    assert!(h.rect("process-log-kill").is_some());
    h.press("process-log-kill");
    assert!(h.a11y_text().contains("Stop this process?"));
    h.press("process-log-kill-cancel");
    assert_eq!(
        h.requests
            .try_iter()
            .filter(|r| matches!(r, Request::ProcessKill { .. }))
            .count(),
        0
    );

    h.press("process-log-kill");
    h.press("process-log-kill-confirm");
    let kills = h
        .requests
        .try_iter()
        .filter(|r| matches!(r, Request::ProcessKill { .. }))
        .count();
    assert_eq!(kills, 1);
    h.rt.update(|s, _| {
        s.apply(Reply::ProcessKill {
            process_id: "bp_kill".into(),
            result: Err("already exited".into()),
        });
    });
    h.settle();
    assert!(h.a11y_text().contains("Kill failed: already exited"));
    assert!(h.rect("process-log-kill").is_some());
}

#[test]
fn chip_opens_viewer_without_folding_command_row() {
    let procs = json!([proc_json(
        "bp_1",
        "cargo test --workspace",
        "running",
        None,
        "2026-12-29T20:00:00Z",
        None,
        true,
        Some("c_run")
    )]);
    let mut h = Harness::new("proc_chip", WIDE, procs, simple_messages());
    h.write_log("bp_1", "running tests\n", false);
    h.rt.update(|s, _| {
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
    h.settle();
    let expanded_before = h.rt.state.expanded.clone();
    let chip_key = h.rt.state.chats["s1"]
        .rows
        .iter()
        .find_map(|r| match &r.kind {
            RowKind::Tool { call, .. } if call.id == "c_run" => {
                Some(format!("proc-chip-{}", r.key))
            }
            _ => None,
        })
        .expect("process chip key");
    h.press(&chip_key);
    assert!(h.rt.state.process_log.is_some());
    assert_eq!(h.rt.state.expanded, expanded_before);
}

#[test]
fn narrow_phone_fits_and_idle_finished_has_no_layer_effects() {
    let procs = json!([proc_json(
        "bp_done",
        "cargo build --all-targets",
        "exited",
        Some(0),
        "2026-12-29T20:00:00Z",
        Some("2026-12-29T20:01:00Z"),
        true,
        None
    )]);
    let mut h = Harness::new("proc_narrow", PHONE, procs, simple_messages());
    h.press("overview-toggle");
    h.press("section-processes-head");
    let rect = h.rect("section-processes").expect("processes section");
    assert!(rect[0] + rect[2] <= h.size.0 + 0.5);
    assert!(!h.rt.state.has_running_clock());
    assert!(!h.rt.has_layer_effects_in_chunks());
}
