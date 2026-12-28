use std::collections::HashSet;

use serde_json::json;

use super::rows::{Context, Gap, Row, RowKind, TurnStatus, rows};
use super::types::{AccessRequest, Bot, Message, Role, ToolCall};

fn msg(id: &str, role: Role, content: &str) -> Message {
    Message {
        id: id.into(),
        role,
        content: content.into(),
        created_at: "2026-03-01T10:00:00Z".into(),
        ..Message::default()
    }
}

fn call(id: &str, result: Option<&str>, is_error: bool) -> ToolCall {
    ToolCall {
        id: id.into(),
        tool_name: "read".into(),
        arguments: json!({"path": "a"}),
        result: result.map(str::to_owned),
        is_error,
        duration_ms: None,
    }
}

fn day(stamp: &str) -> String {
    stamp.chars().take(10).collect()
}

fn build(messages: &[Message], running: bool, open: &[&str]) -> Vec<Row> {
    let open: HashSet<String> = open.iter().map(|s| (*s).to_owned()).collect();
    let ctx = Context {
        bots: &[],
        session_id: "s",
        running,
        open: &open,
        access: &[],
        delivery: &Default::default(),
        waiting: &[],
    };
    rows(messages, &ctx, day)
}

fn keys(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.key.as_str()).collect()
}

/// A question, a step with a tool, and the answer.
fn worked() -> Vec<Message> {
    let mut step = msg("a", Role::Assistant, "Let me look.");
    step.thinking = Some("hmm".into());
    step.tool_calls = vec![call("t1", Some("ok"), false), call("t2", Some("no"), true)];
    vec![
        msg("u", Role::User, "go"),
        step,
        msg("b", Role::Assistant, "Done."),
    ]
}

#[test]
fn a_finished_turn_folds_its_steps_and_keeps_what_failed() {
    let rows = build(&worked(), false, &[]);
    assert_eq!(keys(&rows), ["day-u", "u", "turn:b", "a:t2", "b"]);
    assert!(matches!(
        &rows[2].kind,
        RowKind::Turn {
            status: TurnStatus::Done,
            open: false,
            can_toggle: true,
            ..
        }
    ));
}

#[test]
fn an_opened_turn_shows_every_step_in_order() {
    let rows = build(&worked(), false, &["turn:b"]);
    assert_eq!(
        keys(&rows),
        ["day-u", "u", "turn:b", "a:think", "a", "a:t1", "a:t2", "b"]
    );
    assert_eq!(rows[5].gap, Gap::Block);
    assert_eq!(rows[6].gap, Gap::Tight);
}

#[test]
fn a_running_turn_is_open_and_marks_the_open_call() {
    let mut step = msg("a", Role::Assistant, "");
    step.tool_calls = vec![call("t", None, false)];
    let rows = build(&[msg("u", Role::User, "go"), step], true, &[]);
    assert!(matches!(
        &rows[2].kind,
        RowKind::Turn {
            status: TurnStatus::Running,
            can_toggle: false,
            ..
        }
    ));
    assert!(matches!(&rows[3].kind, RowKind::Tool { running: true, .. }));
    // Asked, and nothing has come yet.
    let waiting = build(&[msg("u", Role::User, "go")], true, &[]);
    assert_eq!(keys(&waiting), ["day-u", "u", "turn:u"]);
}

#[test]
fn turns_that_stopped_or_failed_say_so() {
    let status = |result, is_error| {
        let mut step = msg("a", Role::Assistant, "");
        step.tool_calls = vec![call("t", result, is_error)];
        match &build(&[step], false, &[])[1].kind {
            RowKind::Turn { status, .. } => *status,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(status(None, false), TurnStatus::Interrupted);
    assert_eq!(status(Some("x"), true), TurnStatus::Failed);
    assert_eq!(status(Some("x"), false), TurnStatus::Done);
}

#[test]
fn an_answer_alone_has_no_line_and_turns_are_spaced_apart() {
    let rows = build(
        &[
            msg("a", Role::User, "one"),
            msg("b", Role::Assistant, "two"),
            msg("c", Role::User, "three"),
        ],
        false,
        &[],
    );
    assert_eq!(keys(&rows), ["day-a", "a", "b", "c"]);
    assert_eq!((rows[2].gap, rows[3].gap), (Gap::Block, Gap::Turn));
}

#[test]
fn user_messages_get_their_cards_in_the_webs_order() {
    let mut from_session = msg("o", Role::User, "[Scheduled ping — \"x\"]\nfrom a session");
    from_session.origin_session_id = Some("s9".into());
    from_session.origin_title = Some("Planner".into());
    let mut automation = msg("au", Role::User, "nightly");
    automation.via = Some("automation".into());
    let mut telegram = msg("tg", Role::User, "from my phone");
    telegram.via = Some("telegram".into());
    let rows = build(
        &[
            msg(
                "w",
                Role::User,
                "[worker \"W\" (abcdef123) finished: completed]\nok",
            ),
            from_session,
            automation,
            msg("p", Role::User, "[Scheduled ping — \"Daily\"]\nReport"),
            msg("m", Role::User, "[Agent mailbox — M.md on main]\nbody"),
            telegram,
        ],
        false,
        &[],
    );
    let kinds: Vec<_> = rows[1..].iter().map(|r| &r.kind).collect();
    assert!(matches!(kinds[0], RowKind::Worker(w, _) if w.short_id == "abcdef12"));
    assert!(matches!(
        kinds[1],
        RowKind::Origin {
            task: true,
            badge: "Task from",
            ..
        }
    ));
    assert!(matches!(
        kinds[2],
        RowKind::Origin {
            badge: "Automation",
            ..
        }
    ));
    assert!(matches!(kinds[3], RowKind::Ping { name, .. } if name == "Daily"));
    assert!(matches!(kinds[4], RowKind::Mailbox(..)));
    assert!(matches!(kinds[5], RowKind::User { telegram: true, .. }));
}

#[test]
fn sent_mail_stays_in_sight_in_a_folded_turn() {
    let bot = |id: &str, name: &str| Bot {
        id: id.into(),
        session_id: id.into(),
        name: name.into(),
        kind: "personal".into(),
        ..Bot::default()
    };
    let mut step = msg("a", Role::Assistant, "");
    step.tool_calls = vec![ToolCall {
        id: "s".into(),
        tool_name: "message_bot".into(),
        arguments: json!({"to": "Nova", "text": "hi"}),
        result: Some("ok".into()),
        ..ToolCall::default()
    }];
    let open = HashSet::new();
    let bots = [bot("me", "Me"), bot("n", "Nova")];
    let access = [AccessRequest {
        status: "pending".into(),
        path: "/x".into(),
        ..AccessRequest::default()
    }];
    let ctx = Context {
        bots: &bots,
        session_id: "me",
        running: false,
        open: &open,
        access: &access,
        delivery: &Default::default(),
        waiting: &[],
    };
    let rows = rows(&[step, msg("b", Role::Assistant, "Sent.")], &ctx, day);
    assert_eq!(
        keys(&rows),
        ["day-turn:b", "turn:b", "a:s", "b", "access-/x"]
    );
    assert!(matches!(&rows[2].kind, RowKind::Mail { sent: Some(_), .. }));
}

#[test]
fn checkpoints_and_reports_are_rows() {
    let rows = build(
        &[
            msg("c", Role::System, "[mahcode:bot-checkpoint] head\nSummary."),
            msg("t", Role::Tool, "raw"),
        ],
        false,
        &[],
    );
    assert!(matches!(&rows[1].kind, RowKind::Compaction { summary } if summary == "Summary."));
    assert_eq!(rows.len(), 2);
}
