use chrono::{Duration, Utc};
use mahcode_core::{MessageId, Role, Session, SessionId};
use serde_json::json;

use super::child_links::{ChildSpawn, link_spawned_children, messages_with_child_links};
use super::{Database, MessageRecord, ProjectRecord, ToolCallRecord};

fn call(name: &str, arguments: serde_json::Value, result: Option<&str>) -> ToolCallRecord {
    ToolCallRecord {
        id: format!("call-{name}"),
        session_id: SessionId::new(),
        message_id: None,
        tool_name: name.into(),
        arguments,
        result: result.map(str::to_string),
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    }
}

fn message(tool_calls: Vec<ToolCallRecord>) -> MessageRecord {
    MessageRecord {
        id: MessageId::new(),
        session_id: SessionId::new(),
        role: Role::Assistant,
        content: String::new(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
        tool_calls,
    }
}

fn child(prompt: &str) -> ChildSpawn {
    ChildSpawn {
        session_id: SessionId::new(),
        initial_prompt: Some(prompt.into()),
    }
}

#[test]
fn foreground_calls_link_to_children_by_initial_prompt_in_order() {
    let first = child("Review the diff");
    let second = child("Review the diff");
    let other = child("Write tests");
    let messages = vec![
        message(vec![
            call("read", json!({"path": "a"}), Some("x")),
            call(
                "subagent",
                json!({"name": "reviewer", "prompt": "  Review the diff "}),
                Some("ok"),
            ),
        ]),
        message(vec![
            call(
                "subagent",
                json!({"name": "reviewer", "task": "Review the diff"}),
                Some("ok"),
            ),
            call(
                "subagent",
                json!({"name": "coder", "prompt": "Write tests"}),
                Some("done"),
            ),
            call(
                "subagent",
                json!({"name": "coder", "prompt": "Unknown task"}),
                Some("err"),
            ),
        ]),
    ];
    let links = link_spawned_children(&messages, &[first.clone(), second.clone(), other.clone()]);
    assert_eq!(links[0], vec![None, Some(first.session_id.0.to_string())]);
    assert_eq!(
        links[1],
        vec![
            Some(second.session_id.0.to_string()),
            Some(other.session_id.0.to_string()),
            None,
        ]
    );
}

#[test]
fn background_results_keep_their_own_child_and_reserve_it() {
    let bg = child("Same task");
    let fg = child("Same task");
    let bg_result = json!({
        "status": "spawned",
        "mode": "background",
        "child_session_id": bg.session_id.0.to_string(),
    })
    .to_string();
    let messages = vec![message(vec![
        call(
            "subagent",
            json!({"prompt": "Same task"}),
            Some("fg result"),
        ),
        call(
            "spawn_agent",
            json!({"prompt": "Same task"}),
            Some(&bg_result),
        ),
    ])];
    let links = link_spawned_children(&messages, &[bg.clone(), fg.clone()]);
    assert_eq!(
        links[0],
        vec![
            Some(fg.session_id.0.to_string()),
            Some(bg.session_id.0.to_string())
        ]
    );
}

#[test]
fn serialized_messages_gain_child_session_id_only_on_linked_calls() {
    let linked = child("Investigate");
    let messages = vec![message(vec![
        call("glob", json!({"pattern": "*"}), Some("")),
        call("subagent", json!({"prompt": "Investigate"}), Some("found")),
    ])];
    let value = messages_with_child_links(&messages, std::slice::from_ref(&linked)).unwrap();
    let calls = value[0]["tool_calls"].as_array().unwrap();
    assert!(calls[0].get("child_session_id").is_none());
    assert_eq!(
        calls[1]["child_session_id"],
        json!(linked.session_id.0.to_string())
    );
}

#[test]
fn list_child_spawns_returns_direct_children_with_initial_prompt_oldest_first() {
    let db = Database::open_in_memory().unwrap();
    let project = ProjectRecord {
        id: "child-links".into(),
        path: "/tmp/child-links".into(),
        name: "child-links".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    db.insert_session(&parent).unwrap();
    let mut older = Session::new("coder", "subagent", Some(parent.id));
    older.created_at = Utc::now() - Duration::seconds(10);
    let newer = Session::new("reviewer", "subagent", Some(parent.id));
    let grandchild = Session::new("helper", "subagent", Some(newer.id));
    db.store_background_child_session_with_prompt(&newer, None, "Second task")
        .unwrap();
    db.store_background_child_session_with_prompt(&older, None, "First task")
        .unwrap();
    db.store_background_child_session_with_prompt(&grandchild, None, "Nested task")
        .unwrap();

    let spawns = db.list_child_spawns(&parent.id).unwrap();
    assert_eq!(
        spawns,
        vec![
            ChildSpawn {
                session_id: older.id,
                initial_prompt: Some("First task".into()),
            },
            ChildSpawn {
                session_id: newer.id,
                initial_prompt: Some("Second task".into()),
            },
        ]
    );
}
