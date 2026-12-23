//! The HTTP and MCP surface of Bot Context, and its schema migration.

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::bot_context_test_support::{Fixture, finished, fixture, wait_for};
use crate::mcp::{JsonRpcRequest, handle_mcp_request};
use crate::routes::build_router;

async fn call(fx: &Fixture, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = build_router(fx.state.clone())
        .oneshot(request)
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
async fn items_pin_only_on_content_edits_and_undo_detects_conflicts() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let base = "/api/bots/b1/context";
    let (status, item) = call(
        &fx,
        Method::POST,
        &format!("{base}/items"),
        Some(json!({"section":"focus","text":"Ship it","pinned":false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (item["pinned"].clone(), item["edited_by"].clone()),
        (json!(false), json!("user"))
    );
    let uri = format!("{base}/items/{}", item["id"].as_str().unwrap());

    let (_, done) = call(&fx, Method::PATCH, &uri, Some(json!({"status":"done"}))).await;
    assert_eq!(done["pinned"], false, "a status change does not pin");
    let (_, edited) = call(&fx, Method::PATCH, &uri, Some(json!({"text":"Ship v2"}))).await;
    assert_eq!(edited["pinned"], true, "a text edit pins");
    let (_, unpinned) = call(&fx, Method::PATCH, &uri, Some(json!({"pinned":false}))).await;
    assert_eq!(unpinned["pinned"], false);
    let (_, explicit) = call(
        &fx,
        Method::PATCH,
        &uri,
        Some(json!({"section":"key_facts","pinned":false})),
    )
    .await;
    assert_eq!(explicit["pinned"], false, "an explicit pinned wins");

    let (_, log) = call(&fx, Method::GET, &format!("{base}/changes?limit=50"), None).await;
    let changes = log["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 5);
    assert_eq!(changes[0]["trigger"], "user");
    assert_eq!(changes[4]["action"], "add");
    let undo = |index: usize| {
        format!(
            "{base}/changes/{}/undo",
            changes[index]["id"].as_str().unwrap()
        )
    };

    let (status, _) = call(&fx, Method::POST, &undo(2), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "the item changed since");
    let (status, _) = call(&fx, Method::POST, &undo(0), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&fx, Method::POST, &undo(0), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(fx.state.db.context_items("b1").unwrap()[0].section, "focus");

    let (status, _) = call(&fx, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&fx, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, log) = call(&fx, Method::GET, &format!("{base}/changes?limit=1"), None).await;
    let delete = log["changes"][0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &fx,
        Method::POST,
        &format!("{base}/changes/{delete}/undo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(fx.texts(&bot), ["Ship v2"]);

    let (status, _) = call(
        &fx,
        Method::POST,
        &format!("{base}/items"),
        Some(json!({"section":"nope","text":"x"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn view_and_manual_update() {
    let fx = fixture();
    let bot = fx.bot("b1", false);
    fx.turn(&bot, "FACT: focus | From the API", "ok");
    let (status, _) = call(&fx, Method::POST, "/api/bots/b1/context/update", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, patched) = call(
        &fx,
        Method::PATCH,
        "/api/bots/b1",
        Some(json!({"context_enabled":true})),
    )
    .await;
    assert_eq!(patched["context_enabled"], true);

    let mut events = fx.state.event_bus.subscribe();
    let (status, body) = call(&fx, Method::POST, "/api/bots/b1/context/update", None).await;
    assert_eq!(
        (status, body),
        (StatusCode::ACCEPTED, json!({"started":true}))
    );
    wait_for(&mut events, finished).await;
    let (_, view) = call(&fx, Method::GET, "/api/bots/b1/context", None).await;
    assert_eq!(view["enabled"], true);
    assert_eq!(view["updating"], false);
    assert_eq!(view["version"], 1);
    assert_eq!(view["pending_messages"], 0);
    assert_eq!(view["budget_chars"], 8000);
    assert!(view["last_error"].is_null() && view["updated_at"].is_i64());
    assert_eq!(
        view["items"][0]["source_quote"],
        "FACT: focus | From the API"
    );
    let rendered = view["rendered"].as_str().unwrap();
    assert_eq!(
        view["rendered_chars"].as_u64().unwrap() as usize,
        rendered.chars().count()
    );
}

fn tool(fx: &Fixture, name: &str, arguments: Value) -> Value {
    let request = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(json!(1)),
        method: "tools/call".into(),
        params: Some(json!({ "name": name, "arguments": arguments })),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let response = runtime.block_on(handle_mcp_request(&fx.state, request));
    serde_json::to_value(response).unwrap()
}

#[test]
fn mcp_tools_read_and_save_without_a_note() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let saved = tool(
        &fx,
        "bot_context_save",
        json!({"bot_id":"b1","section":"key_facts","text":"DB at /var/db"}),
    );
    assert!(saved["error"].is_null(), "{saved}");
    let item = fx.state.db.context_items("b1").unwrap().remove(0);
    assert_eq!((item.edited_by.as_str(), item.pinned), ("bot", false));
    assert!(fx.state.db.context_pending_notes("b1").unwrap().is_empty());
    let read = tool(&fx, "bot_context_get", json!({"bot_id":"b1"}));
    assert!(read.to_string().contains("DB at /var/db"));
    let secret = tool(
        &fx,
        "bot_context_save",
        json!({"bot_id":"b1","section":"key_facts","text":"password: hunter2abc"}),
    );
    assert!(
        !secret["error"].is_null() || secret["result"]["isError"] == true,
        "{secret}"
    );
    assert_eq!(fx.texts(&bot).len(), 1);
}

#[test]
fn old_schema_migrates_twice_and_rows_go_with_the_bot() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("old.db");
    {
        // The pre-context schema, with the old NOT NULL checkpoint owner.
        let db = crate::Database::open(&path).unwrap();
        db.lock()
            .execute_batch(
                "DROP TABLE bot_context_items; DROP TABLE bot_context_changes;
                 DROP TABLE bot_context_state; DROP TABLE bot_context_notes;
                 ALTER TABLE bots DROP COLUMN context_enabled;
                 DROP TABLE bot_checkpoints;
                 CREATE TABLE bot_checkpoints (
                    id TEXT PRIMARY KEY,
                    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                    summary TEXT NOT NULL, tail_start_message_id TEXT,
                    divider_message_id TEXT, compactor_model TEXT NOT NULL,
                    context_tokens_before INTEGER,
                    pending_external_seed INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL);",
            )
            .unwrap();
    }
    for _ in 0..2 {
        let db = crate::Database::open(&path).unwrap();
        let conn = db.lock();
        for (table, column) in [
            ("bots", "context_enabled"),
            ("bot_checkpoints", "context_snapshot"),
        ] {
            assert!(crate::db::db_migrations::table_column_exists(&conn, table, column).unwrap());
        }
    }
    let fx = fixture();
    let bot = fx.bot("b1", true);
    tool(
        &fx,
        "bot_context_save",
        json!({"bot_id":"b1","section":"focus","text":"Gone soon"}),
    );
    fx.state.db.context_attempt_started(&bot.id, 1).unwrap();
    fx.state.db.delete_session(&bot.session_id).unwrap();
    let conn = fx.state.db.lock();
    for table in [
        "bot_context_items",
        "bot_context_changes",
        "bot_context_state",
    ] {
        let rows: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "{table}");
    }
}
