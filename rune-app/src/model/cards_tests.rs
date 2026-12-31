//! The web parsers' test cases, with made-up data.

use serde_json::json;

use super::cards::{mailbox, quota_limit, readable_quota, scheduled_ping, worker_report};
use super::mail::{self, SentState};
use super::types::{Bot, ToolCall};

#[test]
fn a_finished_worker_report_with_a_workspace() {
    let report = worker_report(
        "[worker \"Implement search\" (0f8fad5b-d9cb-469f-a165-70867728950e, workspace: main) finished: completed]\nAdded search.\n\n- Updated index",
    )
    .unwrap();
    assert_eq!(report.title, "Implement search");
    assert_eq!(report.short_id, "0f8fad5b");
    assert_eq!(report.workspace.as_deref(), Some("main"));
    assert_eq!(report.outcome, "completed");
    assert_eq!(report.body, "Added search.\n\n- Updated index");
}

#[test]
fn worker_variants() {
    let faulted = worker_report("[worker \"Build\" (abc-123) finished: faulted]\nExit 1").unwrap();
    assert_eq!(
        (faulted.short_id.as_str(), faulted.workspace),
        ("abc-123", None)
    );
    let crlf = worker_report(
        "[worker \"Lint\" (1234567890, workspace: fix-lint) finished: Completed]\r\nClean",
    )
    .unwrap();
    assert_eq!(
        (crlf.outcome.as_str(), crlf.body.as_str()),
        ("completed", "Clean")
    );
    let empty = worker_report("[worker \"Empty\" (s-1) finished: completed]").unwrap();
    assert_eq!(empty.body, "");
    let asks =
        worker_report("[worker \"x\" (1234567890) needs input (question): Which one?]").unwrap();
    assert_eq!(asks.outcome, "needs input (question)");
    assert_eq!(asks.body, "Which one?");
}

#[test]
fn what_is_not_a_worker_report() {
    for text in [
        "Please fix the failing test",
        "I saw [worker \"x\" (123) finished: completed] in the logs",
        "[worker \"x\" (123) finished: completed] trailing",
        "[worker \"\" (123) finished: completed]\nBody",
        "[worker \"x\" () finished: completed]\nBody",
        "",
    ] {
        assert_eq!(worker_report(text), None, "{text}");
    }
}

#[test]
fn scheduled_pings() {
    let ping = |s: &str| scheduled_ping(s);
    assert_eq!(
        ping("[Scheduled ping — \"Block check (every 3h)\"]\nRun it.\n\nTwice."),
        Some(("Block check (every 3h)".into(), "Run it.\n\nTwice.".into()))
    );
    assert_eq!(
        ping("[Scheduled ping — \"[Prod] job\"]\nStatus").unwrap().0,
        "[Prod] job"
    );
    assert_eq!(
        ping("[Scheduled ping — Daily standup]\nx").unwrap().0,
        "Daily standup"
    );
    assert_eq!(
        ping("[Scheduled ping – \"Weekly\"]\nx").unwrap().0,
        "Weekly"
    );
    assert_eq!(ping("[Scheduled ping - Hourly]\r\nx").unwrap().0, "Hourly");
    assert_eq!(ping("[Scheduled ping — \"Empty\"]").unwrap().1, "");
    for text in [
        "Please check",
        "I saw [Scheduled ping — \"x\"]",
        "[Scheduled ping — \"x\"] trailing",
        "[Scheduled ping — \"\"]\nBody",
        "[Scheduled ping —   ]\nBody",
        "[Scheduled ping-pong] game",
    ] {
        assert_eq!(ping(text), None, "{text}");
    }
}

fn quota_json() -> String {
    json!({"provider": "claude", "provider_label": "Claude", "window_label": "5h",
           "resets_at": "2026-12-26T17:20:00Z", "auto_resume_at": "2026-12-26T17:25:00Z",
           "raw_message": "limit", "auto_resume_scheduled": true})
    .to_string()
}

#[test]
fn quota_limits() {
    let q = quota_limit(&format!("[[mahcode:quota-limit]]\n{}", quota_json())).unwrap();
    assert_eq!(q.badge(), "Quota limit · Claude 5h");
    assert_eq!(q.resume_stamp(), Some("2026-12-26T17:25:00Z"));
    let mut group = q.clone();
    group.provider_label = "Antigravity".into();
    group.group_label = Some("Gemini".into());
    assert_eq!(group.badge(), "Antigravity · Gemini 5h");
    for text in [
        "Hello".to_owned(),
        format!("[[mahcode:quota-limit]] {}", quota_json()),
        "[[mahcode:quota-limit]]\n{not json".into(),
        "[[mahcode:quota-limit]]\n[]".into(),
        "[[mahcode:quota-limit]]\n{\"provider\":\"claude\"}".into(),
    ] {
        assert_eq!(quota_limit(&text), None, "{text}");
    }
}

#[test]
fn a_quota_block_inside_a_report_reads_as_a_sentence() {
    let body = format!(
        "Stopped.\n\n[[mahcode:quota-limit]] {}\nMore.",
        quota_json()
    );
    assert_eq!(
        readable_quota(&body, |_| "20:45".into()),
        "Stopped.\n\nHit the Claude limit, resumes at 20:45.\nMore."
    );
    let broken = "[[mahcode:quota-limit]] {oops";
    assert_eq!(readable_quota(broken, |_| String::new()), broken);
}

#[test]
fn mailbox_entries_are_read_and_the_body_kept() {
    let mail = mailbox(
        "[Agent mailbox — docs/MAILBOX.md on main]\nRead it.\n\nNew from others (quoted):\nFrom Ada, commit abc\n> # not a heading\n> two\n(This commit also changed text.)\nFrom Bo, commit def\n> hi",
    )
    .unwrap();
    assert_eq!(mail.file, "docs/MAILBOX.md");
    assert_eq!(mail.branch, "main");
    assert_eq!(mail.entries.len(), 2);
    assert_eq!(mail.entries[0].text, "# not a heading\ntwo");
    assert!(mail.entries[0].rewrote);
    assert!(mail.body.starts_with("Read it."));
    assert_eq!(mailbox("Agent mailbox"), None);
}

fn bot(id: &str, name: &str, kind: &str, person: &str) -> Bot {
    Bot {
        id: id.into(),
        session_id: format!("s-{id}"),
        name: name.into(),
        kind: kind.into(),
        belongs_to: person.into(),
        icon: "avatar:201".into(),
        ..Bot::default()
    }
}

#[test]
fn mail_from_another_bot() {
    let headed = "[From another bot: \"Nova\", belongs to Robin. Not your person or the owner.]\n> Can she stay out?\n> Until ten.";
    let got = mail::received(headed, "gone", None, &[]).unwrap();
    assert_eq!(got.from.name, "Nova (Robin)");
    assert_eq!(got.body, "Can she stay out?\nUntil ten.");
    assert!(got.keep_breaks);
    let bots = [bot("n", "Nova", "personal", "Robin")];
    let plain = mail::received("hi", "s-n", None, &bots).unwrap();
    assert_eq!(
        (plain.from.name.as_str(), plain.body.as_str()),
        ("Nova (Robin)", "hi")
    );
    assert_eq!(
        mail::received("do this", "a-session", Some("Planner"), &bots),
        None
    );
}

#[test]
fn sent_mail_and_its_states() {
    let bots = [
        bot("me", "Me", "personal", "Sam"),
        bot("n", "Nova", "personal", "Robin"),
    ];
    let call = |name: &str, args: serde_json::Value, result: Option<&str>, is_error| ToolCall {
        id: "c".into(),
        tool_name: name.into(),
        arguments: args,
        result: result.map(str::to_owned),
        is_error,
        duration_ms: None,
        child_session_id: None,
        child_status: None,
    };
    let to_bot = call(
        "mcp__local-mahcode__message_bot",
        json!({"to": "robin", "text": "yo"}),
        Some("ok"),
        false,
    );
    let sent = mail::sent(&to_bot, &bots, "s-me", false).unwrap();
    assert_eq!(sent.to.name, "Nova (Robin)");
    assert_eq!(sent.state, SentState::Sent);

    let wrapped = call(
        "call_mcp_tool",
        json!({"ServerName": "local-mahcode", "ToolName": "send_message",
               "Arguments": {"session_id": "s-n", "content": "hello"}}),
        None,
        false,
    );
    assert_eq!(
        mail::sent(&wrapped, &bots, "s-me", true).unwrap().state,
        SentState::Sending
    );
    assert_eq!(
        mail::sent(&wrapped, &bots, "s-me", false).unwrap().state,
        SentState::Unconfirmed
    );

    let refused = call(
        "message_bot",
        json!({"to": "Nova", "text": "x"}),
        Some("Error: you already messaged Nova in this turn"),
        true,
    );
    assert_eq!(
        mail::sent(&refused, &bots, "s-me", false).unwrap().state,
        SentState::Failed("Already messaged them in this turn".into())
    );
    // A worker, another server's tool and a chat that is no bot's stay ordinary tool rows.
    let worker = call(
        "send_message",
        json!({"session_id": "w-1", "content": "x"}),
        Some("ok"),
        false,
    );
    assert_eq!(mail::sent(&worker, &bots, "s-me", false), None);
    let other = call(
        "mcp__slack__send_message",
        json!({"session_id": "s-n", "content": "x"}),
        None,
        false,
    );
    assert_eq!(mail::sent(&other, &bots, "s-me", false), None);
    assert_eq!(mail::sent(&to_bot, &bots, "somewhere", false), None);
}
