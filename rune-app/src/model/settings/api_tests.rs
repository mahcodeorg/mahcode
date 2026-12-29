use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use serde_json::json;

use super::api;
use super::types::MailboxInput;
use crate::model::api::Client;
use crate::model::source::Source;

fn fake_server(status: &str, body: &str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let status = status.to_owned();
    let body = body.to_owned();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let mut raw = Vec::new();
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            let s = String::from_utf8_lossy(&raw);
            if let Some(pos) = s.find("\r\n\r\n") {
                let headers = &s[..pos];
                let len = headers
                    .lines()
                    .find_map(|l| {
                        let lower = l.to_ascii_lowercase();
                        lower
                            .strip_prefix("content-length:")
                            .and_then(|v| v.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if raw.len() >= pos + 4 + len {
                    break;
                }
            }
        }
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        String::from_utf8_lossy(&raw).into_owned()
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn fixtures_refuse_writes() {
    let source = Source::Fixtures(std::path::PathBuf::from("."));
    assert!(api::patch_bot(&source, "b1", &json!({"name":"X"})).is_err());
    assert!(api::delete_bot(&source, "b1", false).is_err());
    assert!(api::telegram_connect(&source, "secret-token").is_err());
    assert!(api::save_mailbox(&source, "b1", &MailboxInput::default()).is_err());
}

#[test]
fn patch_bot_sends_only_given_fields_and_returns_updated_bot() {
    let (url, server) = fake_server(
        "200 OK",
        r#"{"id":"b1","session_id":"s1","name":"New Name","description":"Desc","icon":"avatar:201","kind":"project"}"#,
    );
    let source = Source::Daemon(Client::new(&url));
    let bot = api::patch_bot(&source, "b1", &json!({ "name": "New Name" })).unwrap();
    let req = server.join().unwrap();
    assert!(req.starts_with("PATCH /api/bots/b1 "));
    assert!(req.ends_with(r#"{"name":"New Name"}"#));
    assert_eq!(bot.name, "New Name");
}

#[test]
fn patch_bot_surfaces_daemon_error() {
    let (url, _) = fake_server("400 Bad Request", r#"{"message":"Name already taken"}"#);
    let source = Source::Daemon(Client::new(&url));
    let err = api::patch_bot(&source, "b1", &json!({ "name": "Dup" })).unwrap_err();
    assert_eq!(err.status, 400);
    assert_eq!(err.message, "Name already taken");
}

#[test]
fn mailbox_conflict_preserves_error_code() {
    let (url, _) = fake_server(
        "409 Conflict",
        r#"{"error":"mailbox_in_use","message":"Already watched by Other Bot"}"#,
    );
    let source = Source::Daemon(Client::new(&url));
    let err = api::save_mailbox(
        &source,
        "b1",
        &MailboxInput {
            enabled: true,
            file: "docs/MAILBOX.md".into(),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.status, 409);
    assert_eq!(err.code.as_deref(), Some("mailbox_in_use"));
    assert_eq!(err.message, "Already watched by Other Bot");
}

#[test]
fn telegram_connect_redacts_token_from_errors() {
    let token = "123456:TEST_SECRET_TOKEN_XYZ";
    let (url, server) = fake_server(
        "400 Bad Request",
        &format!(r#"{{"message":"Rejected token {token}"}}"#),
    );
    let source = Source::Daemon(Client::new(&url));
    let err = api::telegram_connect(&source, token).unwrap_err();
    let _ = server.join().unwrap();
    assert!(!err.message.contains(token));
    assert!(err.message.contains("[redacted]"));
}

#[test]
fn delete_bot_passes_delete_folder_query() {
    let (url, server) = fake_server("200 OK", r#"{"deleted":true,"id":"b1"}"#);
    let source = Source::Daemon(Client::new(&url));
    api::delete_bot(&source, "b1", true).unwrap();
    let req = server.join().unwrap();
    assert!(req.starts_with("DELETE /api/bots/b1?delete_folder=true "));
}
