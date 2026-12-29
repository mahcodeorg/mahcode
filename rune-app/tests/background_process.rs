//! Headless Runtime tests for background process chips on tool rows and grouped cards.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1280.0, 820.0);
const NARROW: (f32, f32) = (390.0, 820.0);

fn write_fixtures(name: &str, messages: Value, processes: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1",
        "session_id": "s1",
        "name": "Builder",
        "description": "Runs long builds",
        "icon": "avatar:201",
        "status": "idle"
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
    std::fs::write(dir.join("processes_s1.json"), processes.to_string()).unwrap();
    Source::Fixtures(dir)
}

fn shell_call(id: &str, command: &str) -> Value {
    json!({
        "id": id,
        "tool_name": "shell",
        "arguments": {"command": command},
        "result": "started in background",
        "is_error": false
    })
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
}

impl Harness {
    fn open(name: &str, messages: Value, processes: Value, size: (f32, f32)) -> Self {
        let source = write_fixtures(name, messages, processes);
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("bgproc-test", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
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
            for f in folds {
                s.toggle_turn(&f);
            }
        });
        self.rt.frame(1.0 / 60.0);
    }

    fn emit(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }

    fn a11y(&self) -> String {
        self.rt.a11y_json()
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn first_row_key_matching(&self, pred: impl Fn(&RowKind) -> bool) -> Option<String> {
        self.rt
            .state
            .chats
            .get("s1")?
            .rows
            .iter()
            .find(|r| pred(&r.kind))
            .map(|r| r.key.clone())
    }
}

#[test]
fn single_row_chip_height_equal_no_layers_and_spoken_label() {
    let msgs = json!([
        msg("u1", "user", "Start two commands", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([shell_call("c_run", "cargo watch -x test")])
        ),
        msg("a2", "assistant", "Watching tests now.", json!([])),
        msg(
            "a3",
            "assistant",
            "",
            json!([shell_call("c_plain", "echo hello")])
        ),
        msg("a4", "assistant", "Done.", json!([]))
    ]);
    let procs = json!([{
        "id": "bp1",
        "command": "cargo watch -x test",
        "status": "running",
        "started_at": "2026-03-01T10:00:00Z",
        "tool_call_id": "c_run",
        "detached": false,
        "exit_code": null
    }]);
    let mut h = Harness::open("bgproc_single", msgs, procs, WIDE);
    h.open_all_turns();

    let run_row = h
        .first_row_key_matching(|k| matches!(k, RowKind::Tool { call, .. } if call.id == "c_run"))
        .expect("running tool row");
    let plain_row = h
        .first_row_key_matching(|k| matches!(k, RowKind::Tool { call, .. } if call.id == "c_plain"))
        .expect("plain tool row");

    assert!(h.rect(&format!("proc-chip-{run_row}")).is_some());
    assert!(h.rect(&format!("proc-chip-{plain_row}")).is_none());

    let h_with = h.rect(&format!("line-{run_row}")).unwrap()[3];
    let h_without = h.rect(&format!("line-{plain_row}")).unwrap()[3];
    assert!(
        (h_with - h_without).abs() < 0.5,
        "row height must match with ({h_with}) and without ({h_without}) chip"
    );

    let a11y = h.a11y();
    assert!(
        a11y.contains("background process · running"),
        "expected chip words in spoken label: {a11y}"
    );
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "single tool row with process chip must add no layer effects"
    );
}

#[test]
fn grouped_card_open_chip_on_row_closed_chip_in_head() {
    let msgs = json!([
        msg("u1", "user", "Run suite", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([
                shell_call("c1", "cargo test --lib"),
                shell_call("c2", "cargo watch -x check")
            ])
        ),
        msg("a2", "assistant", "Done.", json!([]))
    ]);
    // The finished one comes first: it must not hide the running one from the closed head.
    let procs = json!([{
        "id": "bp1",
        "command": "cargo watch -x check",
        "status": "running",
        "started_at": "2026-03-01T10:00:00Z",
        "tool_call_id": "c2",
        "detached": false,
        "exit_code": null
    }, {
        "id": "bp0",
        "command": "cargo test --lib",
        "status": "exited",
        "started_at": "2026-03-01T09:00:00Z",
        "tool_call_id": "c1",
        "detached": false,
        "exit_code": 0
    }]);
    let mut h = Harness::open("bgproc_group", msgs, procs, WIDE);
    h.open_all_turns();

    let group_key = h
        .first_row_key_matching(|k| matches!(k, RowKind::ToolGroup { .. }))
        .expect("group row");
    let (k1, k2) = match &h
        .rt
        .state
        .chats
        .get("s1")
        .unwrap()
        .rows
        .iter()
        .find(|r| r.key == group_key)
        .unwrap()
        .kind
    {
        RowKind::ToolGroup { calls } => (calls[0].key.clone(), calls[1].key.clone()),
        _ => unreachable!(),
    };

    // Open by default: chips are only on the rows, not in the group head.
    assert!(h.rt.find(&format!("proc-chip-{group_key}")).is_none());
    assert!(h.rt.find(&format!("proc-chip-{k1}")).is_some());
    assert!(h.rt.find(&format!("proc-chip-{k2}")).is_some());

    // Close the card: chip appears in the head, before Done.
    h.rt.click(&format!("line-{group_key}"));
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.find(&format!("proc-chip-{group_key}")).is_some());
    assert!(h.rt.find(&format!("proc-chip-{k2}")).is_none());
    let a11y = h.a11y();
    assert!(a11y.contains("background process · running, Done, collapsed"));
}

#[test]
fn finished_ok_failed_live_events_and_stale_running_reply() {
    let msgs = json!([
        msg("u1", "user", "Run jobs", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([
                shell_call("c_ok", "echo ok"),
                shell_call("c_fail", "exit 1"),
                shell_call("c_kill", "sleep 99")
            ])
        ),
        msg("a2", "assistant", "Started.", json!([]))
    ]);
    let procs = json!([
        {
            "id": "bp_ok",
            "command": "echo ok",
            "status": "exited",
            "started_at": "2026-03-01T10:00:00Z",
            "tool_call_id": "c_ok",
            "detached": false,
            "exit_code": 0
        },
        {
            "id": "bp_fail",
            "command": "exit 1",
            "status": "exited",
            "started_at": "2026-03-01T10:00:00Z",
            "tool_call_id": "c_fail",
            "detached": false,
            "exit_code": 1
        }
    ]);
    let mut h = Harness::open("bgproc_states", msgs, procs, WIDE);
    h.open_all_turns();

    let (k_ok, k_fail, k_kill) = match &h
        .rt
        .state
        .chats
        .get("s1")
        .unwrap()
        .rows
        .iter()
        .find_map(|r| match &r.kind {
            RowKind::ToolGroup { calls } => Some(calls),
            _ => None,
        })
        .unwrap()[..]
    {
        [a, b, c] => (a.key.clone(), b.key.clone(), c.key.clone()),
        _ => panic!("expected 3 grouped calls"),
    };

    assert!(h.rect(&format!("proc-chip-{k_ok}")).is_some());
    assert!(h.rect(&format!("proc-chip-{k_fail}")).is_some());
    assert!(h.rect(&format!("proc-chip-{k_kill}")).is_none());

    // Live start event adds chip and bumps revision.
    let rev_before = h.rt.state.chats["s1"].revision;
    h.emit(Event::ProcessStarted {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp_kill".into(),
            command: "sleep 99".into(),
            status: "running".into(),
            started_at: "2026-03-01T10:00:05Z".into(),
            tool_call_id: Some("c_kill".into()),
            detached: false,
            exit_code: None,
            ..Default::default()
        },
    });
    assert!(h.rt.state.chats["s1"].revision > rev_before);
    assert!(h.rect(&format!("proc-chip-{k_kill}")).is_some());
    assert_eq!(
        h.rt.state.chats["s1"].process_by_call["c_kill"],
        ("running".to_owned(), None)
    );

    // Live finish event updates chip to killed and bumps revision.
    let rev_mid = h.rt.state.chats["s1"].revision;
    h.emit(Event::ProcessFinished {
        session_id: "s1".into(),
        process: BackgroundProcessWire {
            id: "bp_kill".into(),
            command: "sleep 99".into(),
            status: "killed".into(),
            started_at: "2026-03-01T10:00:05Z".into(),
            tool_call_id: Some("c_kill".into()),
            detached: false,
            exit_code: None,
            ..Default::default()
        },
    });
    assert!(h.rt.state.chats["s1"].revision > rev_mid);
    assert_eq!(
        h.rt.state.chats["s1"].process_by_call["c_kill"],
        ("killed".to_owned(), None)
    );

    // An older GET /processes answer reporting running MUST NOT revert killed -> running.
    h.rt.update(|s, _| {
        s.apply(Reply::Processes {
            session_id: "s1".into(),
            processes: Ok(vec![BackgroundProcessWire {
                id: "bp_kill".into(),
                command: "sleep 99".into(),
                status: "running".into(),
                started_at: "2026-03-01T10:00:05Z".into(),
                tool_call_id: Some("c_kill".into()),
                detached: false,
                exit_code: None,
                ..Default::default()
            }]),
        });
    });
    assert_eq!(
        h.rt.state.chats["s1"].process_by_call["c_kill"],
        ("killed".to_owned(), None)
    );
}

#[test]
fn narrow_390_uses_short_running_label() {
    let msgs = json!([
        msg("u1", "user", "Watch", json!([])),
        msg(
            "a1",
            "assistant",
            "",
            json!([shell_call("c1", "cargo watch -x test --workspace")])
        ),
        msg("a2", "assistant", "Running.", json!([]))
    ]);
    let procs = json!([{
        "id": "bp1",
        "command": "cargo watch -x test --workspace",
        "status": "running",
        "started_at": "2026-03-01T10:00:00Z",
        "tool_call_id": "c1",
        "detached": false,
        "exit_code": null
    }]);
    let mut h = Harness::open("bgproc_narrow", msgs, procs, NARROW);
    h.open_all_turns();
    let row = h
        .first_row_key_matching(|k| matches!(k, RowKind::Tool { .. }))
        .expect("tool row");
    let chip = h.rect(&format!("proc-chip-{row}")).expect("chip");
    assert!(
        chip[2] < 80.0,
        "only the short word fits beside it: {chip:?}"
    );
    // Read aloud in full, because "running" alone says nothing about what runs.
    assert!(h.a11y().contains("(Done), background process · running"));
}
