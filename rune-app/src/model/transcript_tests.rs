use serde_json::json;

use super::transcript::{Transcript, tool_brief, tool_line};
use super::types::{Message, Page, Role, ToolCall};

fn msg(id: &str, role: Role, content: &str) -> Message {
    Message {
        id: id.into(),
        role,
        content: content.into(),
        created_at: "2026-03-01T10:00:00Z".into(),
        ..Message::default()
    }
}

fn page(ids: &[&str], has_more: bool) -> Page {
    Page {
        messages: ids.iter().map(|i| msg(i, Role::User, i)).collect(),
        has_more,
    }
}

fn ids(t: &Transcript) -> Vec<&str> {
    t.messages.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn older_pages_go_in_front_without_duplicates() {
    let mut t = Transcript::from_page(page(&["c", "d"], true));
    assert_eq!(t.oldest_id(), Some("c"));
    assert_eq!(t.prepend_older(page(&["a", "b", "c"], true)), 2);
    assert_eq!(ids(&t), ["a", "b", "c", "d"]);
    assert!(t.has_more);
}

#[test]
fn a_page_with_nothing_new_ends_paging() {
    let mut t = Transcript::from_page(page(&["a"], true));
    assert_eq!(t.prepend_older(page(&["a"], true)), 0);
    assert!(!t.has_more);
}

#[test]
fn newer_messages_replace_or_append() {
    let mut t = Transcript::from_page(page(&["a", "b"], false));
    let mut changed = msg("b", Role::User, "edited");
    changed.via = Some("telegram".into());
    t.merge_latest(vec![changed, msg("c", Role::User, "c")]);
    assert_eq!(ids(&t), ["a", "b", "c"]);
    assert_eq!(t.messages[1].content, "edited");
}

#[test]
fn a_tool_brief_is_the_command_or_path_on_one_line() {
    assert_eq!(
        tool_brief(&json!({"description": "d", "command": "\nls -a\npwd"})),
        "ls -a"
    );
    assert_eq!(tool_brief(&json!("{\"path\":\"src/a.rs\"}")), "src/a.rs");
    assert_eq!(tool_brief(&json!({"limit": 3, "other": "v"})), "other: v");
    assert_eq!(tool_brief(&json!({"Path": "a"})), "a");
    assert_eq!(tool_brief(&json!({"steps": [1, 2, 3]})), "3 steps");
    assert_eq!(tool_brief(&json!(null)), "");
}

#[test]
fn mcp_tools_show_the_tool_and_its_server() {
    let call = |tool_name: &str, arguments| ToolCall {
        tool_name: tool_name.into(),
        arguments,
        ..ToolCall::default()
    };
    let plain = tool_line(&call("mcp__garden__water", json!({"sort": "name"})));
    assert_eq!(
        (plain.name.as_str(), plain.server.as_str()),
        ("water", "garden")
    );
    assert_eq!(plain.brief, "sort: name");
    let wrapped = tool_line(&call(
        "call_mcp_tool",
        json!({"ServerName": "garden", "ToolName": "water", "Arguments": {"path": "bed"}}),
    ));
    assert_eq!(
        (wrapped.name.as_str(), wrapped.brief.as_str()),
        ("water", "bed")
    );
}

#[test]
fn a_refresh_merges_when_it_overlaps_and_replaces_when_it_would_leave_a_hole() {
    let mut t = Transcript::from_page(page(&["a", "b"], false));
    t.refresh(page(&["b", "c"], true), false);
    assert_eq!(ids(&t), ["a", "b", "c"]);
    assert!(!t.has_more, "what is known about older messages stays");
    t.refresh(page(&["x", "y"], true), false);
    assert_eq!(ids(&t), ["x", "y"]);
    assert!(t.has_more);
}
