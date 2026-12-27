//! Integration tests for `POST /api/sessions/{id}/fork`.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_core::{Message, SessionId};
use rusqlite::params;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::{ProjectRecord, ToolCallRecord};
use crate::routes::{AppState, build_router};
use crate::routes_bots_tests::build_test_state;

fn fixture() -> (AppState, Router, TempDir) {
    let dir = TempDir::new().expect("temp dir");
    let state = build_test_state(dir.path());
    state
        .db
        .insert_project(&ProjectRecord {
            id: "proj-a".to_string(),
            path: format!("{}/proj-a", dir.path().display()),
            name: "proj-a".to_string(),
            created_at: chrono::Utc::now(),
        })
        .expect("insert project");
    let router = build_router(state.clone());
    (state, router, dir)
}

async fn send_json(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = if let Some(json_body) = body {
        builder = builder.header("content-type", "application/json");
        Body::from(json_body.to_string())
    } else {
        Body::empty()
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .expect("request executes");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    let json: Value = serde_json::from_slice(&bytes).expect("valid json response");
    (status, json)
}

#[tokio::test]
async fn fork_session_clones_messages_tools_watchdog_and_attachments() {
    let (state, router, _dir) = fixture();

    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/sessions",
        Some(json!({
            "project_id": "proj-a",
            "agent": "coder",
            "title": "Design review"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let src_sid: SessionId = created["id"].as_str().unwrap().parse().unwrap();
    let ws_id = created["workspace_id"].as_str().map(ToOwned::to_owned);
    let attach_url = format!("/api/sessions/{src_sid}/attachments/pic.png");

    {
        let conn = state.db.lock();
        conn.execute(
            "UPDATE sessions SET selected_model = 'test-model', model_selected_at = 5000, \
             permission_mode = 'accept-edits', migration_strategy = 'summary', \
             migration_summary_model = 'small-model', working_dir = '/tmp/work', \
             inference_session_id = 'ext-123', last_engine = 'claude', \
             external_model = 'claude-3', external_synced_at = 999, \
             pinned_at = 111, archived_at = 222 \
             WHERE id = ?1",
            params![src_sid.0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_engine_bindings \
             (session_id, engine, conversation_id, model, synced_at, created_at, updated_at) \
             VALUES (?1, 'claude', 'conv-1', 'test-model', 10, 1, 10)",
            params![src_sid.0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_watchdog (session_id, enabled, updated_at) VALUES (?1, 1, 99)",
            params![src_sid.0],
        )
        .unwrap();
    }
    let mut first = Message::user(src_sid, format!("See {attach_url}"));
    let mut second = Message::assistant(src_sid, "Done");
    second.thinking = Some("hmm".into());
    first.created_at = chrono::Utc::now() - chrono::Duration::seconds(10);
    second.created_at = chrono::Utc::now() - chrono::Duration::seconds(5);
    state.db.insert_message(&first).unwrap();
    state.db.insert_message(&second).unwrap();
    state
        .db
        .insert_tool_call(&ToolCallRecord {
            id: "tc-1".into(),
            session_id: src_sid,
            message_id: Some(second.id),
            tool_name: "read".into(),
            arguments: json!({ "path": "a" }),
            result: Some("ok".into()),
            is_error: false,
            duration_ms: Some(15),
            created_at: chrono::Utc::now(),
        })
        .unwrap();

    let src_attach_dir = state.transcript_mgr.attachments_dir(&src_sid);
    std::fs::create_dir_all(&src_attach_dir).unwrap();
    std::fs::write(src_attach_dir.join("pic.png"), b"png-bytes").unwrap();

    let (st, forked) = send_json(
        &router,
        Method::POST,
        &format!("/api/sessions/{src_sid}/fork"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let dst_sid: SessionId = forked["id"].as_str().unwrap().parse().unwrap();
    assert_ne!(dst_sid, src_sid);
    assert_eq!(forked["title"], "Design review (fork)");
    assert_eq!(forked["status"], "idle");
    assert_eq!(forked["selected_model"], "test-model");
    assert_eq!(forked["permission_mode"], "accept-edits");
    assert_eq!(forked["working_dir"], "/tmp/work");
    assert_eq!(forked["workspace_id"].as_str(), ws_id.as_deref());
    assert!(forked["pinned_at"].is_null());
    assert!(forked["archived_at"].is_null());
    assert!(forked["last_engine"].is_null());

    // Attachment copied on disk.
    let dst_attach_file = state.transcript_mgr.attachments_dir(&dst_sid).join("pic.png");
    assert_eq!(std::fs::read(dst_attach_file).unwrap(), b"png-bytes");

    // Messages cloned with attachment URL rewritten, tool call remapped.
    let messages = state.db.list_messages(&dst_sid).unwrap();
    assert_eq!(messages.len(), 2);
    assert_ne!(messages[0].id, first.id);
    assert_eq!(
        messages[0].content,
        format!("See /api/sessions/{dst_sid}/attachments/pic.png")
    );
    assert_ne!(messages[1].id, second.id);
    assert_eq!(messages[1].content, "Done");
    assert_eq!(messages[1].tool_calls.len(), 1);
    assert_ne!(messages[1].tool_calls[0].id, "tc-1");
    assert_eq!(messages[1].tool_calls[0].tool_name, "read");

    {
        let conn = state.db.lock();
        // Cleared columns & no engine bindings copied.
        let (inf_id, last_engine, ext_model, ext_synced): (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<i64>,
        ) = conn
            .query_row(
                "SELECT inference_session_id, last_engine, external_model, external_synced_at \
                 FROM sessions WHERE id = ?1",
                params![dst_sid.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert!(inf_id.is_some_and(|id| id != "ext-123"));
        assert!(last_engine.is_none());
        assert!(ext_model.is_none());
        assert!(ext_synced.is_none());

        let bindings: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM session_engine_bindings WHERE session_id = ?1",
                params![dst_sid.0],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bindings, 0);

        // Watchdog copied.
        let watchdog: (i64, i64) = conn
            .query_row(
                "SELECT enabled, updated_at FROM session_watchdog WHERE session_id = ?1",
                params![dst_sid.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(watchdog, (1, 99));

        // Source session remains unmodified.
        let (src_title, src_inf, src_bindings): (String, Option<String>, i64) = (
            conn.query_row(
                "SELECT title FROM sessions WHERE id = ?1",
                params![src_sid.0],
                |row| row.get(0),
            )
            .unwrap(),
            conn.query_row(
                "SELECT inference_session_id FROM sessions WHERE id = ?1",
                params![src_sid.0],
                |row| row.get(0),
            )
            .unwrap(),
            conn.query_row(
                "SELECT COUNT(*) FROM session_engine_bindings WHERE session_id = ?1",
                params![src_sid.0],
                |row| row.get(0),
            )
            .unwrap(),
        );
        assert_eq!(src_title, "Design review");
        assert_eq!(src_inf.as_deref(), Some("ext-123"));
        assert_eq!(src_bindings, 1);
    }
}

#[tokio::test]
async fn fork_session_untitled_when_source_title_missing_or_empty() {
    let (_state, router, _dir) = fixture();

    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/sessions",
        Some(json!({
            "project_id": "proj-a",
            "agent": "coder",
            "title": "   "
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let src_id = created["id"].as_str().unwrap();

    let (st, forked) = send_json(
        &router,
        Method::POST,
        &format!("/api/sessions/{src_id}/fork"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(forked["title"], "Untitled session (fork)");
}

#[tokio::test]
async fn fork_session_returns_404_for_unknown_and_400_for_bot() {
    let (_state, router, _dir) = fixture();

    let unknown_id = SessionId::new();
    let (st, _) = send_json(
        &router,
        Method::POST,
        &format!("/api/sessions/{unknown_id}/fork"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, bot) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({
            "name": "Alpha",
            "description": "Bot",
            "instructions": "Help"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let bot_session_id = bot["session_id"].as_str().unwrap();

    let (st, err) = send_json(
        &router,
        Method::POST,
        &format!("/api/sessions/{bot_session_id}/fork"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .unwrap_or("")
            .contains("POST /api/bots/{id}/fork")
    );
}
