use chrono::Utc;
use mahcode_core::{Message, Session};
use serde_json::json;

use crate::ProjectRecord;
use crate::db::{Database, ToolCallRecord};
use crate::reflection::digest::{build_session_digest, redact_secrets};

#[test]
fn redact_secrets_scrubs_keys_tokens_bearer_and_private_keys() {
    let raw = concat!(
        "OpenAI sk-proj1234567890abcdef1234\n",
        "GitHub ghp_1234567890abcdef12345678\n",
        "Slack xoxb-1234567890-abcdef1234\n",
        "AWS AKIAIOSFODNN7EXAMPLE\n",
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig\n",
        "api_key=\"0123456789abcdef0123456789abcdef0123\"\n",
        "password: supersecretvalue1234567890abcdef123456\n",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----\n",
        "normal text stays intact"
    );
    let redacted = redact_secrets(raw);
    assert!(!redacted.contains("sk-proj"));
    assert!(!redacted.contains("ghp_1234"));
    assert!(!redacted.contains("xoxb-1234"));
    assert!(!redacted.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(!redacted.contains("eyJhbGciOiJIUzI1NiJ9"));
    assert!(!redacted.contains("0123456789abcdef0123456789abcdef0123"));
    assert!(!redacted.contains("supersecretvalue1234567890abcdef123456"));
    assert!(!redacted.contains("MIIEowIBAAKCAQEA"));
    assert!(redacted.contains("[REDACTED_PRIVATE_KEY]"));
    assert!(redacted.contains("Bearer [REDACTED]"));
    assert!(redacted.contains("normal text stays intact"));
}

#[test]
fn build_session_digest_truncates_and_formats_tool_calls() {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "p1".into(),
        path: "/tmp/proj".into(),
        name: "proj".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let mut sess = Session::new("coder", "p1", None);
    sess.title = Some("Fix tests".into());
    db.insert_session(&sess).unwrap();

    db.insert_message(&Message::system(sess.id, "hidden system note"))
        .unwrap();
    db.insert_message(&Message::user(sess.id, "first user preference: use cargo nextest"))
        .unwrap();
    let assistant_msg = Message::assistant(sess.id, "A".repeat(900));
    let assistant_id = db.insert_message(&assistant_msg).unwrap();
    db.insert_tool_call(&ToolCallRecord {
        id: "tc-1".into(),
        session_id: sess.id,
        message_id: Some(assistant_id),
        tool_name: "shell".into(),
        arguments: json!({"cmd": "cargo test --workspace", "extra": "x".repeat(200)}),
        result: Some("failed".into()),
        is_error: true,
        duration_ms: Some(10),
        created_at: Utc::now(),
    })
    .unwrap();
    db.insert_message(&Message::user(sess.id, "middle message ".repeat(30)))
        .unwrap();
    db.insert_message(&Message::user(sess.id, "final user message"))
        .unwrap();

    // Unbounded check: system skipped, assistant truncated, tool formatted
    let full = build_session_digest(&db, sess.id, 40_000).unwrap();
    assert_eq!(full.user_message_count, 3);
    assert!(!full.text.contains("hidden system note"));
    assert!(full.text.contains("tool:shell "));
    assert!(full.text.contains("[error]"));
    assert!(full.text.contains("..."));

    // Tight budget preserves first user message + newest tail
    let tight = build_session_digest(&db, sess.id, 350).unwrap();
    assert!(tight.text.chars().count() <= 350);
    assert!(tight.text.contains("first user preference"));
    assert!(tight.text.contains("final user message"));
}
