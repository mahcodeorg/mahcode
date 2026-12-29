//! Unit tests for `model::processes`, ported from `frontend/src/session/processModel.test.ts`.

use chrono::{DateTime, Utc};
use mahcode_app::model::processes::{
    LAST_LOG_LINE_MAX, ProcessTone, Processes, clean_log, command_label, elapsed_ms, engine_label,
    last_log_line, list_view, merge_snapshot, meta, sort, status_text, tone, upsert,
};
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage, parse};

const T0: i64 = 1_794_823_200_000; // 2026-11-16T10:00:00Z

fn iso(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap()
        .to_rfc3339()
}

fn proc_base() -> BackgroundProcessWire {
    BackgroundProcessWire {
        id: "bp_1".into(),
        session_id: "s1".into(),
        engine: "native".into(),
        command: "npm run dev".into(),
        cwd: Some("/repo".into()),
        status: "running".into(),
        exit_code: None,
        pid: Some(4242),
        started_at: iso(T0),
        ended_at: None,
        log_path: "/data/processes/bp_1.log".into(),
        killable: true,
        detached: false,
        tool_call_id: Some("call_1".into()),
    }
}

#[test]
fn sorts_running_first_then_newest_first() {
    let a = BackgroundProcessWire {
        id: "a".into(),
        status: "exited".into(),
        exit_code: Some(0),
        started_at: iso(T0 + 3000),
        ..proc_base()
    };
    let b = BackgroundProcessWire {
        id: "b".into(),
        started_at: iso(T0),
        ..proc_base()
    };
    let c = BackgroundProcessWire {
        id: "c".into(),
        started_at: iso(T0 + 1000),
        ..proc_base()
    };
    let d = BackgroundProcessWire {
        id: "d".into(),
        status: "killed".into(),
        started_at: iso(T0 + 5000),
        ..proc_base()
    };
    let ids: Vec<_> = sort(&[a, b, c, d]).into_iter().map(|p| p.id).collect();
    assert_eq!(ids, vec!["c", "b", "d", "a"]);
}

#[test]
fn caps_overview_list_and_counts_running() {
    let list: Vec<_> = (0..7)
        .map(|i| BackgroundProcessWire {
            id: format!("p{i}"),
            started_at: iso(T0 + i),
            status: if i < 2 { "running" } else { "exited" }.into(),
            exit_code: Some(0),
            ..proc_base()
        })
        .collect();
    let view = list_view(&list, false);
    assert_eq!(view.rows.len(), 5);
    assert_eq!(view.rows[0].id, "p1");
    assert_eq!(view.rows[1].id, "p0");
    assert_eq!(view.total, 7);
    assert_eq!(view.running, 2);
    assert_eq!(view.failed, 0);
    assert!(view.has_more);
    assert_eq!(list_view(&list, true).rows.len(), 7);
}

#[test]
fn upsert_never_lets_finished_process_revert_to_running() {
    let mut state = Processes::default();
    let finished = BackgroundProcessWire {
        status: "exited".into(),
        exit_code: Some(0),
        ended_at: Some(iso(T0 + 1000)),
        ..proc_base()
    };
    assert!(upsert(&mut state, finished));
    assert!(!upsert(&mut state, proc_base()));
    assert_eq!(state.list[0].status, "exited");
}

#[test]
fn merge_snapshot_keeps_finished_and_event_only() {
    let mut state = Processes::default();
    let finished = BackgroundProcessWire {
        status: "exited".into(),
        exit_code: Some(0),
        ended_at: Some(iso(T0 + 1000)),
        ..proc_base()
    };
    upsert(&mut state, finished);
    merge_snapshot(
        &mut state,
        vec![
            proc_base(),
            BackgroundProcessWire {
                id: "bp_2".into(),
                started_at: iso(T0 + 2000),
                ..proc_base()
            },
        ],
        None,
    );
    assert_eq!(
        state.list.iter().find(|p| p.id == "bp_1").unwrap().status,
        "exited"
    );
    let ids: Vec<_> = state.list.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["bp_2", "bp_1"]);

    let mut state2 = Processes::default();
    upsert(
        &mut state2,
        BackgroundProcessWire {
            id: "late".into(),
            ..proc_base()
        },
    );
    merge_snapshot(&mut state2, vec![proc_base()], None);
    let mut ids2: Vec<_> = state2.list.iter().map(|p| p.id.as_str()).collect();
    ids2.sort();
    assert_eq!(ids2, vec!["bp_1", "late"]);
}

#[test]
fn merge_snapshot_with_request_time_drops_stale_running() {
    let mut state = Processes::default();
    upsert(
        &mut state,
        BackgroundProcessWire {
            id: "old".into(),
            started_at: "2026-01-01T00:00:00Z".into(),
            ..proc_base()
        },
    );
    upsert(
        &mut state,
        BackgroundProcessWire {
            id: "new".into(),
            started_at: "2026-01-01T00:10:00Z".into(),
            ..proc_base()
        },
    );
    let req_ms = DateTime::parse_from_rfc3339("2026-01-01T00:05:00Z")
        .unwrap()
        .timestamp_millis();
    merge_snapshot(&mut state, vec![], Some(req_ms));
    let ids: Vec<_> = state.list.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["new"]);
}

#[test]
fn formats_elapsed_and_exit_meta() {
    assert_eq!(meta(&proc_base(), T0 + 372_000), "6m 12s");
    let exited = BackgroundProcessWire {
        status: "exited".into(),
        exit_code: Some(2),
        ended_at: Some(iso(T0 + 41_000)),
        ..proc_base()
    };
    assert_eq!(meta(&exited, T0 + 999_999), "exit 2 · 41s");
    assert_eq!(elapsed_ms(&exited, 0), Some(41_000));
    let killed = BackgroundProcessWire {
        status: "killed".into(),
        ended_at: Some(iso(T0 + 5_000)),
        ..proc_base()
    };
    assert_eq!(meta(&killed, 0), "killed · 5s");
    let lost = BackgroundProcessWire {
        status: "lost".into(),
        ..proc_base()
    };
    assert_eq!(meta(&lost, T0), "lost");
    let bad = BackgroundProcessWire {
        started_at: "nope".into(),
        ..proc_base()
    };
    assert_eq!(elapsed_ms(&bad, T0), None);
}

#[test]
fn maps_tones_status_and_engine_labels() {
    assert_eq!(tone(&proc_base()), ProcessTone::Running);
    assert_eq!(
        tone(&BackgroundProcessWire {
            status: "exited".into(),
            exit_code: Some(0),
            ..proc_base()
        }),
        ProcessTone::Success
    );
    assert_eq!(
        tone(&BackgroundProcessWire {
            status: "exited".into(),
            exit_code: Some(1),
            ..proc_base()
        }),
        ProcessTone::Failed
    );
    assert_eq!(
        tone(&BackgroundProcessWire {
            status: "killed".into(),
            ..proc_base()
        }),
        ProcessTone::Failed
    );
    assert_eq!(
        tone(&BackgroundProcessWire {
            status: "lost".into(),
            ..proc_base()
        }),
        ProcessTone::Lost
    );
    assert_eq!(
        status_text(&BackgroundProcessWire {
            status: "exited".into(),
            exit_code: Some(0),
            ..proc_base()
        }),
        "Exited 0"
    );
    assert_eq!(
        status_text(&BackgroundProcessWire {
            status: "killed".into(),
            ..proc_base()
        }),
        "Killed"
    );
    assert_eq!(engine_label("native"), None);
    assert_eq!(engine_label("antigravity"), Some("Antigravity"));
    assert_eq!(engine_label("claude_code"), Some("Claude Code"));
    assert_eq!(engine_label("future_engine"), None);
}

#[test]
fn clean_log_and_last_log_line_handle_ansi_cr_utf8_and_truncated_escapes() {
    assert_eq!(clean_log("\x1b[32mok\x1b[0m done"), "ok done");
    assert_eq!(clean_log("\x1b]0;title\x07x"), "x");
    assert_eq!(clean_log("\x1b]0;title\x1b\\y"), "y");
    assert_eq!(clean_log("10%\r50%\r100%\nnext\r\n"), "100%\nnext\n");
    assert_eq!(clean_log("abc\x1b[31"), "abc");
    assert_eq!(clean_log("abc\x1b"), "abc");
    assert_eq!(clean_log("abc\x1b]0;unterminated"), "abc");
    assert_eq!(clean_log("\x1b[32mcut"), "cut");
    assert_eq!(clean_log("\x1bMup"), "up");
    assert_eq!(clean_log("\x1b\x01ok"), "\x01ok");

    assert_eq!(
        last_log_line(
            Some("Compiling a\n\x1b[1mFinished\x1b[0m in 2s\n\n  \n"),
            LAST_LOG_LINE_MAX
        ),
        "Finished in 2s"
    );
    assert_eq!(
        last_log_line(Some("[==   ] 10%\r[=====] 100%"), LAST_LOG_LINE_MAX),
        "[=====] 100%"
    );
    assert_eq!(last_log_line(None, LAST_LOG_LINE_MAX), "");
    assert_eq!(
        last_log_line(Some(&"x".repeat(300)), 10),
        format!("{}…", "x".repeat(9))
    );
    // Multibyte UTF-8 characters must never panic or split mid-character.
    let utf8 = "é".repeat(200);
    let out = last_log_line(Some(&utf8), LAST_LOG_LINE_MAX);
    assert_eq!(out.chars().count(), LAST_LOG_LINE_MAX);
    assert!(out.ends_with('…'));
}

#[test]
fn labels_multiline_commands_by_first_line() {
    assert_eq!(command_label("cd app &&\nnpm test"), "cd app &&");
    assert_eq!(command_label("  cargo build  "), "cargo build");
}

#[test]
fn parses_process_output_and_unknown_engine_or_status() {
    let raw = r#"{"kind":"event","type":"process_output","session_id":"s1","process_id":"bp_1","tail":"hello\n"}"#;
    assert_eq!(
        parse(raw),
        Some(ServerMessage::Event(Event::ProcessOutput {
            session_id: "s1".into(),
            process_id: "bp_1".into(),
            tail: "hello\n".into(),
        }))
    );

    let wire: BackgroundProcessWire = serde_json::from_str(
        r#"{"id":"bp_9","engine":"mystery","status":"paused","command":"ls","started_at":"2026-01-01T00:00:00Z"}"#,
    )
    .unwrap();
    assert_eq!(wire.engine, "mystery");
    assert_eq!(wire.status, "paused");
    assert_eq!(tone(&wire), ProcessTone::Failed);
}
