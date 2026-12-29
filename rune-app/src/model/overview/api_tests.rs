use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

use super::api::*;
use super::quota::Provider;
use crate::model::api::Client;
use crate::model::source::Source;

/// A daemon that gives these answers to as many requests, and says what they were.
fn daemon(answers: &'static [(u16, &'static str)]) -> (Source, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let served = thread::spawn(move || {
        let serve = |(status, body): &(u16, &str)| {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            let answer = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{body}",
                body.len()
            );
            reader.get_mut().write_all(answer.as_bytes()).unwrap();
            first.trim().trim_end_matches(" HTTP/1.1").to_owned()
        };
        answers.iter().map(serve).collect()
    });
    (Source::Daemon(Client::new(&url)), served)
}

fn act(
    answers: &'static [(u16, &'static str)],
    act: Act,
) -> (Result<Outcome, Refusal>, Vec<String>) {
    let (source, served) = daemon(answers);
    let result = run(&source, &act);
    (result, served.join().unwrap())
}

#[test]
fn stopping_posts_cancel() {
    let (result, asked) = act(&[(200, "{}")], Act::Stop("a b".into()));
    assert!(result.is_ok());
    assert_eq!(asked, ["POST /api/sessions/a%20b/cancel"]);
}

#[test]
fn deleting_looks_first_and_uses_the_webs_route() {
    let (result, asked) = act(
        &[(200, r#"[{"id": "x", "status": "idle"}]"#), (204, "")],
        Act::Delete("x".into()),
    );
    assert!(result.is_ok());
    assert_eq!(asked, ["GET /api/sessions", "DELETE /api/sessions/x"]);

    let (gone, _) = act(&[(200, "[]"), (404, "{}")], Act::Delete("x".into()));
    assert!(gone.is_ok(), "already gone is deleted");
}

#[test]
fn a_running_session_is_not_deleted() {
    let (refused, asked) = act(
        &[(200, r#"[{"id": "x", "status": "running"}]"#)],
        Act::Delete("x".into()),
    );
    assert_eq!(refused.unwrap_err().message, STILL_RUNNING);
    assert_eq!(asked, ["GET /api/sessions"], "no delete is sent");

    let (unsure, asked) = act(&[(500, "")], Act::Delete("x".into()));
    assert!(unsure.is_err());
    assert_eq!(asked.len(), 1, "nor when the list can't be read");
}

#[test]
fn a_refusal_carries_the_daemons_words() {
    let (result, _) = act(
        &[(409, r#"{"message": "Bot is working"}"#)],
        Act::Compact("b".into()),
    );
    assert_eq!(result.unwrap_err().message, "Bot is working");
    let (result, _) = act(&[(500, "oops")], Act::Stop("x".into()));
    assert_eq!(result.unwrap_err().message, "The daemon answered 500");
}

#[test]
fn compacting_and_checking_say_what_happened() {
    let (done, asked) = act(
        &[(
            200,
            r#"{"compacted_messages": 12, "kept_tail_messages": 3}"#,
        )],
        Act::Compact("b".into()),
    );
    assert_eq!(done.unwrap().message, "Compacted 12 msgs (kept 3).");
    assert_eq!(asked, ["POST /api/bots/b/compact"]);

    let (checked, asked) = act(
        &[(
            200,
            r#"{"summary": "Nothing new", "info": {"mailbox": {"enabled": true}}}"#,
        )],
        Act::CheckMailbox("b".into()),
    );
    let outcome = checked.unwrap();
    assert_eq!(outcome.message, "Nothing new");
    assert!(outcome.mailbox.unwrap().mailbox.unwrap().enabled);
    assert_eq!(asked, ["POST /api/bots/b/mailbox/check"]);
}

#[test]
fn saved_responses_refuse_actions() {
    let refusal = run(
        &Source::Fixtures("/nonexistent".into()),
        &Act::Stop("x".into()),
    );
    assert_eq!(refusal.unwrap_err().status, 0);
}

#[test]
fn a_read_is_a_get_of_the_webs_path() {
    let (source, served) = daemon(&[(200, r#"[{"id": "one"}]"#)]);
    let data = fetch(&source, &Want::Sessions).unwrap();
    assert!(matches!(data, Data::Sessions(list) if list.len() == 1));
    assert_eq!(served.join().unwrap(), ["GET /api/sessions"]);

    let mcp = |mode| {
        Want::Mcp {
            session: "s".into(),
            mode,
        }
        .path()
    };
    assert_eq!(mcp(McpMode::Cached), "/api/sessions/s/mcp");
    assert_eq!(mcp(McpMode::Refresh), "/api/sessions/s/mcp?refresh=1");
    let quota = |provider, force| {
        Want::Quota {
            provider,
            model: "opencode-go/m".into(),
            force,
        }
        .path()
    };
    assert_eq!(quota(Provider::Claude, true), "/api/claude/quota?force=1");
    assert_eq!(quota(Provider::Codex, true), "/api/codex/quota");
    assert_eq!(
        quota(Provider::Go, false),
        "/api/opencode/quota?model=opencode-go%2Fm"
    );
}

#[test]
fn schedules_of_other_bots_are_dropped() {
    let body = r#"{"automations": [{"id": "1", "target_bot_id": "b"},
                                   {"id": "2", "target_bot_id": "c"}]}"#;
    let data = parse(&Want::Schedules("b".into()), body).unwrap();
    assert!(matches!(data, Data::Schedules(list) if list.len() == 1));
    assert!(parse(&Want::Sessions, "<html>").is_err());
}
