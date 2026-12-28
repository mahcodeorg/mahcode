use std::path::PathBuf;

use serde_json::json;

use super::api::{self, PAGE_SIZE};
use super::source::Source;
use super::types::Role;

#[test]
fn bots_parse_with_nulls_and_unknown_fields() {
    let body = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener", "description": null,
        "icon": "avatar:203", "color": "emerald", "status": "running", "unread": true,
        "attention": null, "brand_new_field": 7
    }])
    .to_string();
    let bots = api::parse_bots(&body).unwrap();
    assert_eq!(bots[0].description, "");
    assert!(bots[0].running() && bots[0].unread && !bots[0].private);
    assert!(bots[0].attention.is_none());
}

#[test]
fn messages_parse_roles_tools_and_origin() {
    let body = json!([
        {"id": "1", "role": "user", "content": "hi", "via": "automation",
         "created_at": "2026-01-02T03:04:05Z", "origin_session_id": null},
        {"id": "2", "role": "assistant", "content": null, "thinking": null,
         "tool_calls": [{"id": "c", "tool_name": "read", "arguments": {"path": "a"},
                         "result": null, "is_error": false, "duration_ms": 12}]},
        {"id": "3", "role": "something_new", "content": "x"}
    ])
    .to_string();
    let messages = api::parse_messages(&body).unwrap();
    assert_eq!(messages[0].via.as_deref(), Some("automation"));
    assert_eq!(messages[1].content, "");
    assert_eq!(messages[1].tool_calls[0].duration_ms, Some(12));
    assert_eq!(messages[2].role, Role::Tool);
}

#[test]
fn a_broken_body_is_an_error() {
    assert!(api::parse_bots("<html>").is_err());
    assert!(api::parse_messages("{}").is_err());
}

#[test]
fn paging_asks_before_the_oldest_held_message() {
    assert_eq!(
        api::messages_path("s", None),
        "/api/sessions/s/messages?limit=60"
    );
    assert_eq!(
        api::messages_path("s", Some("m9")),
        "/api/sessions/s/messages?limit=60&before=m9"
    );
}

#[test]
fn fixtures_page_like_the_daemon() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures-paging");
    std::fs::create_dir_all(&dir).unwrap();
    let all: Vec<_> = (0..PAGE_SIZE + 5)
        .map(|i| json!({"id": format!("m{i}"), "role": "user", "content": "x"}))
        .collect();
    std::fs::write(dir.join("m_s.json"), serde_json::to_string(&all).unwrap()).unwrap();
    let source = Source::Fixtures(dir);

    let latest = source.messages("s", None).unwrap();
    assert_eq!(latest.messages.len(), PAGE_SIZE);
    assert!(latest.has_more);
    let older = source.messages("s", Some(&latest.messages[0].id)).unwrap();
    assert_eq!(older.messages.len(), 5);
    assert_eq!(older.messages[0].id, "m0");
    assert!(!older.has_more);
    assert!(
        source
            .messages("unknown", None)
            .unwrap()
            .messages
            .is_empty()
    );
}
