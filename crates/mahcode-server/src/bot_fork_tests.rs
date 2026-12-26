//! Integration tests for `POST /api/bots/{id}/fork`.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_core::SessionId;
use rusqlite::params;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, build_router};
use crate::routes_bots_tests::build_test_state;
use crate::ProjectRecord;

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
async fn fork_project_bot_clones_messages_tools_checkpoints_context_and_attachments() {
    let (state, router, _dir) = fixture();

    // Create source project bot.
    let (st, src) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({
            "name": "Alpha",
            "description": "Primary release bot",
            "icon": "shield",
            "color": "blue",
            "instructions": "Watch CI carefully",
            "model": "test-model",
            "auto_compact_tokens": 250_000,
            "auto_compact_on_idle": false,
            "keep_recent_turns": 5,
            "context_enabled": true,
            "quota_resume_enabled": false
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let src_bot_id = src["id"].as_str().unwrap().to_string();
    let src_sid: SessionId = src["session_id"].as_str().unwrap().parse().unwrap();

    // Populate session metadata, engine binding, watchdog, messages, tool calls,
    // checkpoints, Bot Context tables, telegram settings, and attachments.
    let msg1_id = "src-msg-1".to_string();
    let msg2_id = "src-msg-2".to_string();
    let msg3_id = "src-msg-3".to_string();
    let attach_url = format!("/api/sessions/{src_sid}/attachments/pic.png");
    {
        let conn = state.db.lock();
        conn.execute(
            "UPDATE sessions SET inference_session_id = 'ext-123', last_engine = 'claude', \
             permission_mode = 'plan', migration_strategy = 'summary', \
             migration_summary_model = 'small-model', last_read_at = 4200 \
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
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, created_at) \
             VALUES (?1, ?2, 'user', ?3, NULL, NULL, 100)",
            params![msg1_id, src_sid.0, format!("See {attach_url}")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, created_at) \
             VALUES (?1, ?2, 'assistant', 'Done', 'hmm', '{\"input\":10}', 200)",
            params![msg2_id, src_sid.0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, created_at) \
             VALUES (?1, ?2, 'user', 'Next', NULL, NULL, 300)",
            params![msg3_id, src_sid.0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tool_calls \
             (id, session_id, message_id, tool_name, arguments, result, is_error, duration_ms, created_at) \
             VALUES ('tc-1', ?1, ?2, 'read', '{\"path\":\"a\"}', 'ok', 0, 15, 201)",
            params![src_sid.0, msg2_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_checkpoints \
             (id, bot_id, session_id, summary, tail_start_message_id, divider_message_id, \
              compactor_model, context_tokens_before, pending_external_seed, created_at, context_snapshot) \
             VALUES ('cp-1', ?1, ?2, 'old sum', ?3, ?4, 'comp', 1000, 0, 150, 'snap1')",
            params![src_bot_id, src_sid.0, msg1_id, msg2_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_checkpoints \
             (id, bot_id, session_id, summary, tail_start_message_id, divider_message_id, \
              compactor_model, context_tokens_before, pending_external_seed, created_at, context_snapshot) \
             VALUES ('cp-2', ?1, ?2, 'new sum', ?3, ?4, 'comp', 2000, 0, 250, 'snap2')",
            params![src_bot_id, src_sid.0, msg2_id, msg3_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_context_items \
             (id, bot_id, section, text, status, pinned, edited_by, source_message_id, \
              source_quote, created_at, updated_at, confirmed_at) \
             VALUES ('item-1', ?1, 'facts', 'Rust 2024', 'active', 1, 'user', ?2, 'quote', 10, 20, 30)",
            params![src_bot_id, msg1_id],
        )
        .unwrap();
        let after_json = json!({ "id": "item-1", "text": "Rust 2024" }).to_string();
        conn.execute(
            "INSERT INTO bot_context_changes \
             (id, bot_id, item_id, action, actor, trigger_kind, before_json, after_json, quote, created_at, undone) \
             VALUES ('chg-1', ?1, 'item-1', 'add', 'user', 'manual', NULL, ?2, 'quote', 20, 0)",
            params![src_bot_id, after_json],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_context_state \
             (bot_id, bookmark_message_id, bookmark_at, version, updated_at, \
              last_attempt_at, last_error, built, failed_at, limit_cycle) \
             VALUES (?1, ?2, 300, 7, 305, 310, 'old err', 1, 310, 'cp-2')",
            params![src_bot_id, msg3_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_context_notes (bot_id, line, message_id, created_at) \
             VALUES (?1, 'note line', ?2, 315)",
            params![src_bot_id, msg3_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_telegram (bot_id, enabled, important, emoji) \
             VALUES (?1, 1, 1, '🚀')",
            params![src_bot_id],
        )
        .unwrap();
    }

    // Write attachment file on disk.
    let src_att_dir = state.transcript_mgr.attachments_dir(&src_sid);
    std::fs::create_dir_all(&src_att_dir).unwrap();
    std::fs::write(src_att_dir.join("pic.png"), b"png-bytes").unwrap();

    // Fork the bot (omitting optional fields so they fall back to source).
    let (st, forked) = send_json(
        &router,
        Method::POST,
        &format!("/api/bots/{src_bot_id}/fork"),
        Some(json!({ "name": "Alpha (fork)" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "fork failed: {forked}");
    assert_eq!(forked["description"], "Primary release bot");
    assert_eq!(forked["icon"], "shield");
    assert_eq!(forked["color"], "blue");
    assert_eq!(forked["instructions"], "Watch CI carefully");
    assert_eq!(forked["selected_model"], "test-model");
    assert_eq!(forked["auto_compact_tokens"], 250_000);
    assert_eq!(forked["auto_compact_on_idle"], false);
    assert_eq!(forked["keep_recent_turns"], 5);
    assert_eq!(forked["context_enabled"], true);
    assert_eq!(forked["quota_resume_enabled"], false);
    assert_eq!(forked["telegram_enabled"], true);
    assert_eq!(forked["telegram_important"], true);
    assert_eq!(forked["telegram_emoji"], "🚀");

    let dst_bot_id = forked["id"].as_str().unwrap().to_string();
    let dst_sid: SessionId = forked["session_id"].as_str().unwrap().parse().unwrap();
    assert_ne!(dst_bot_id, src_bot_id);
    assert_ne!(dst_sid, src_sid);

    // Attachment copied on disk.
    let dst_att = state
        .transcript_mgr
        .attachments_dir(&dst_sid)
        .join("pic.png");
    assert_eq!(std::fs::read(dst_att).unwrap(), b"png-bytes");

    let conn = state.db.lock();

    // Session metadata copied, external CLI linkage cleared.
    #[allow(clippy::type_complexity)]
    let (inf, engine, perm, mig, mig_m, read_at): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT inference_session_id, last_engine, permission_mode, \
             migration_strategy, migration_summary_model, last_read_at \
             FROM sessions WHERE id = ?1",
            params![dst_sid.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap();
    assert!(inf.is_none());
    assert!(engine.is_none());
    assert_eq!(perm.as_deref(), Some("plan"));
    assert_eq!(mig.as_deref(), Some("summary"));
    assert_eq!(mig_m.as_deref(), Some("small-model"));
    assert_eq!(read_at.as_deref(), Some("4200"));

    let binding_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM session_engine_bindings WHERE session_id = ?1",
            params![dst_sid.0],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(binding_count, 0);

    let (wd_enabled, wd_at): (i64, i64) = conn
        .query_row(
            "SELECT enabled, updated_at FROM session_watchdog WHERE session_id = ?1",
            params![dst_sid.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((wd_enabled, wd_at), (1, 99));

    // Messages copied with new IDs and rewritten attachment URL.
    let msgs: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, content FROM messages WHERE session_id = ?1 ORDER BY created_at ASC")
            .unwrap();
        stmt.query_map(params![dst_sid.0], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(msgs.len(), 3);
    assert_ne!(msgs[0].0, msg1_id);
    assert_eq!(
        msgs[0].1,
        format!("See /api/sessions/{dst_sid}/attachments/pic.png")
    );
    let new_msg1 = &msgs[0].0;
    let new_msg2 = &msgs[1].0;
    let new_msg3 = &msgs[2].0;

    // Tool call remapped to new_msg2.
    let (tc_id, tc_msg_id): (String, String) = conn
        .query_row(
            "SELECT id, message_id FROM tool_calls WHERE session_id = ?1",
            params![dst_sid.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_ne!(tc_id, "tc-1");
    assert_eq!(&tc_msg_id, new_msg2);

    // Checkpoints: older has pending_external_seed = 0, latest has 1, IDs remapped.
    let cps: Vec<(String, String, String, i64)> = {
        let mut stmt = conn
            .prepare(
                "SELECT summary, tail_start_message_id, divider_message_id, pending_external_seed \
                 FROM bot_checkpoints WHERE session_id = ?1 ORDER BY created_at ASC",
            )
            .unwrap();
        stmt.query_map(params![dst_sid.0], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    };
    assert_eq!(cps.len(), 2);
    assert_eq!(cps[0], ("old sum".into(), new_msg1.clone(), new_msg2.clone(), 0));
    assert_eq!(cps[1], ("new sum".into(), new_msg2.clone(), new_msg3.clone(), 1));

    // Bot Context items, changes, state, notes remapped.
    let (new_item_id, item_src_msg): (String, String) = conn
        .query_row(
            "SELECT id, source_message_id FROM bot_context_items WHERE bot_id = ?1",
            params![dst_bot_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_ne!(new_item_id, "item-1");
    assert_eq!(&item_src_msg, new_msg1);

    let (chg_item_id, chg_after): (String, String) = conn
        .query_row(
            "SELECT item_id, after_json FROM bot_context_changes WHERE bot_id = ?1",
            params![dst_bot_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(chg_item_id, new_item_id);
    let parsed_after: Value = serde_json::from_str(&chg_after).unwrap();
    assert_eq!(parsed_after["id"], new_item_id);

    let (bm_msg, version, err, built, failed_at, limit_cycle): (
        String,
        i64,
        Option<String>,
        i64,
        Option<i64>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT bookmark_message_id, version, last_error, built, failed_at, limit_cycle \
             FROM bot_context_state WHERE bot_id = ?1",
            params![dst_bot_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap();
    assert_eq!(&bm_msg, new_msg3);
    assert_eq!(version, 7);
    assert!(err.is_none());
    assert_eq!(built, 1);
    assert!(failed_at.is_none());
    assert_eq!(limit_cycle.as_deref(), Some("cp-2"));

    let note_msg: String = conn
        .query_row(
            "SELECT message_id FROM bot_context_notes WHERE bot_id = ?1",
            params![dst_bot_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(&note_msg, new_msg3);
}

#[tokio::test]
async fn fork_personal_bot_uses_fresh_folder_and_preserves_owner_and_privacy() {
    let (state, router, dir) = fixture();
    let src_folder = dir.path().join("personal-src");
    let dst_folder = dir.path().join("personal-dst");
    std::fs::create_dir_all(&src_folder).unwrap();
    std::fs::create_dir_all(&dst_folder).unwrap();

    let (st, src) = send_json(
        &router,
        Method::POST,
        "/api/personal-bots",
        Some(json!({
            "name": "Home Helper",
            "folder": src_folder.to_string_lossy(),
            "belongs_to": "Sam",
            "instructions": "Be kind"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let src_id = src["id"].as_str().unwrap().to_string();

    // Mark source bot explicitly non-private for the HTTP test (private bots are
    // gated to 403 by the privacy middleware).
    let src_bot = state.db.get_bot(&src_id).unwrap().unwrap();
    state.db.set_bot_private(&src_bot, false).unwrap();

    // Trying to reuse source folder yields 409 Conflict.
    let (st, body) = send_json(
        &router,
        Method::POST,
        &format!("/api/bots/{src_id}/fork"),
        Some(json!({
            "name": "Home Helper (fork)",
            "folder": src_folder.to_string_lossy()
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "folder_in_use");

    // Forking with a fresh folder succeeds and preserves belongs_to & privacy row.
    let (st, forked) = send_json(
        &router,
        Method::POST,
        &format!("/api/bots/{src_id}/fork"),
        Some(json!({
            "name": "Home Helper (fork)",
            "folder": dst_folder.to_string_lossy()
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{forked}");
    assert_eq!(forked["kind"], "personal");
    assert_eq!(forked["belongs_to"], "Sam");
    assert_eq!(forked["private"], false);
    assert_eq!(forked["instructions"], "Be kind");
    // Privacy row was copied to the forked bot.
    let forked_id = forked["id"].as_str().unwrap();
    let has_privacy_row: i64 = state
        .db
        .lock()
        .query_row(
            "SELECT COUNT(*) FROM bot_privacy WHERE bot_id = ?1",
            params![forked_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(has_privacy_row, 1);
}

#[tokio::test]
async fn fork_missing_bot_and_invalid_name_return_expected_errors() {
    let (_state, router, _dir) = fixture();

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/bots/does-not-exist/fork",
        Some(json!({ "name": "Fork" })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "bot_not_found");

    let (st, src) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Origin" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let src_id = src["id"].as_str().unwrap();

    let (st, body) = send_json(
        &router,
        Method::POST,
        &format!("/api/bots/{src_id}/fork"),
        Some(json!({ "name": "   " })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_name");
}
