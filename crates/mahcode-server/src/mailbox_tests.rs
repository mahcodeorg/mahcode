//! The mailbox through the HTTP routes and the MCP bot tools.

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use mahcode_core::{Message, Session, SessionStatus};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::ToolCallRecord;
use crate::bot_context_test_support::PROJECT;
use crate::mailbox_check::Report;
use crate::mailbox_test_support::{FILE, US, World};
use crate::routes::build_router;

async fn call(
    world: &World,
    method: Method,
    suffix: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let uri = format!("/api/bots/{}/mailbox{suffix}", world.bot.id);
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(json) => {
            builder = builder.header("content-type", "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response = build_router(world.fx.state.clone())
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn read_suggest_save_check_and_remove() {
    let world = World::new();
    let (status, info) = call(&world, Method::GET, "", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        info,
        json!({ "mailbox": null, "email": US, "suggested_file": FILE })
    );

    let (status, error) = call(&world, Method::PUT, "", Some(json!({ "file": "../up" }))).await;
    assert_eq!(
        (status, &error["error"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_mailbox"))
    );

    let body = json!({ "enabled": true, "file": FILE, "instructions": " be brief " });
    let (status, info) = call(&world, Method::PUT, "", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["mailbox"]["branch"], "origin/main");
    assert_eq!(info["mailbox"]["instructions"], "be brief");
    assert!(info["mailbox"]["last_checked_at"].is_i64());

    world.they_write("### ping");
    let (status, checked) = call(&world, Method::POST, "/check", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(checked["summary"], Report::Sent(1).summary());
    assert_eq!(checked["info"]["mailbox"]["last_change"]["author"], "Them");

    let (status, info) = call(&world, Method::DELETE, "", None).await;
    assert_eq!((status, &info["mailbox"]), (StatusCode::OK, &Value::Null));
    let (status, _) = call(&world, Method::POST, "/check", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn tool(
    world: &World,
    name: &str,
    arguments: Value,
    caller: mahcode_core::SessionId,
) -> Value {
    let arguments = arguments.as_object().unwrap().clone();
    crate::mcp::call_tool(&world.fx.state, name, arguments, caller)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_bot_sets_its_mailbox_through_bot_update_but_a_subagent_cannot() {
    let world = World::new();
    let me = world.bot.session_id;
    let set = json!({ "mailbox": { "enabled": true, "file": FILE } });
    let done = tool(&world, "bot_update", set, me).await;
    assert_eq!(done["isError"], false, "{done}");
    let got = tool(&world, "bot_get", json!({}), me).await;
    assert_eq!(got["structuredContent"]["mailbox"]["file"], FILE, "{got}");

    let now = Utc::now();
    let mut child = Session::new("Code", PROJECT, Some(me));
    child.status = SessionStatus::Idle;
    child.created_at = now;
    world.fx.state.db.insert_session(&child).unwrap();
    let arguments = json!({ "bot_id": world.bot.id, "mailbox": null });
    let refused = tool(&world, "bot_update", arguments.clone(), child.id).await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(refused.to_string().contains("cannot change a mailbox"));
    assert!(
        world
            .fx
            .state
            .db
            .mailbox_of_bot(&world.bot.id)
            .unwrap()
            .is_some()
    );

    let removed = tool(&world, "bot_update", arguments, me).await;
    assert_eq!(removed["isError"], false, "{removed}");
    assert!(
        world
            .fx
            .state
            .db
            .mailbox_of_bot(&world.bot.id)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_bot_waiting_for_an_answer_gets_it_later() {
    let world = World::new();
    world.enable().await;
    let session = world.bot.session_id;
    let asked = Message::assistant(session, "Which?");
    world.fx.state.db.insert_message(&asked).unwrap();
    world
        .fx
        .state
        .db
        .insert_tool_call(&ToolCallRecord {
            id: format!("{}:q", asked.id),
            session_id: session,
            message_id: Some(asked.id),
            tool_name: "question".into(),
            arguments: json!({ "question": "Which?" }),
            result: None,
            is_error: false,
            duration_ms: None,
            created_at: Utc::now(),
        })
        .unwrap();
    world.they_write("### while asking");
    assert_eq!(world.check().await, Report::Waiting(1));
    assert!(world.received().is_empty());
}
