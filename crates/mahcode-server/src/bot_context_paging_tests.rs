//! Cursor paging of the Bot Context change log.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use rusqlite::params;
use serde_json::Value;
use tower::ServiceExt;

use crate::bot_context_test_support::{Fixture, fixture};
use crate::routes::build_router;

async fn page(fx: &Fixture, bot: &str, query: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .uri(format!("/api/bots/{bot}/context/changes{query}"))
        .body(Body::empty())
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

fn log(fx: &Fixture, bot: &str, id: &str, created_at: i64) {
    fx.state
        .db
        .lock()
        .execute(
            "INSERT INTO bot_context_changes (bot_id, id, item_id, action, actor, \
             trigger_kind, created_at) VALUES (?1, ?2, 'i', 'add', 'bot', 'idle', ?3)",
            params![bot, id, created_at],
        )
        .unwrap();
}

fn ids(body: &Value) -> Vec<String> {
    body["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn pages_cover_ties_and_ignore_later_arrivals() {
    let fx = fixture();
    fx.bot("b1", true);
    // c0 is older; c1..c5 share one millisecond; ids do not sort like the log.
    log(&fx, "b1", "z0", 10);
    for n in 1..=5 {
        log(&fx, "b1", &format!("c{}", 6 - n), 20);
    }
    let (_, first) = page(&fx, "b1", "?limit=2").await;
    assert_eq!(ids(&first), ["c1", "c2"]);
    assert_eq!(first["next_cursor"], "c2");

    // A change arriving between pages, even in the same millisecond.
    log(&fx, "b1", "late", 20);
    let (_, second) = page(&fx, "b1", "?limit=2&before=c2").await;
    assert_eq!(ids(&second), ["c3", "c4"]);
    let (_, last) = page(&fx, "b1", "?limit=2&before=c4").await;
    assert_eq!(ids(&last), ["c5", "z0"]);
    assert_eq!(
        last["next_cursor"],
        Value::Null,
        "an exactly full last page"
    );
    let (_, end) = page(&fx, "b1", "?before=z0").await;
    assert!(ids(&end).is_empty());
    assert_eq!(end["next_cursor"], Value::Null);

    // Without a cursor, `limit` behaves as before.
    let (_, top) = page(&fx, "b1", "?limit=3").await;
    assert_eq!(ids(&top), ["late", "c1", "c2"]);
    let (_, all) = page(&fx, "b1", "").await;
    assert_eq!(ids(&all).len(), 7);
    assert_eq!(all["next_cursor"], Value::Null);
}

#[tokio::test]
async fn refuses_a_cursor_that_is_not_this_bots() {
    let fx = fixture();
    fx.bot("b1", true);
    fx.bot("b2", true);
    log(&fx, "b1", "mine", 1);
    log(&fx, "b2", "theirs", 2);
    for query in [
        "?before=nope",
        "?before=",
        "?before=theirs",
        "?before=%27%3B--",
    ] {
        let (status, body) = page(&fx, "b1", query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(body["error"], "bad_cursor", "{query}");
    }
    assert_eq!(page(&fx, "b1", "?limit=x").await.0, StatusCode::BAD_REQUEST);
}

#[test]
fn a_page_is_read_in_order_from_the_index() {
    let fx = fixture();
    let conn = fx.state.db.lock();
    let mut stmt = conn
        .prepare(
            "EXPLAIN QUERY PLAN SELECT id FROM bot_context_changes \
             WHERE bot_id = 'b' AND (created_at, rowid) < (1, 1) \
             ORDER BY created_at DESC, rowid DESC LIMIT 20",
        )
        .unwrap();
    let plan: Vec<String> = stmt
        .query_map([], |row| row.get(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let plan = plan.join("; ");
    assert!(plan.contains("idx_bot_context_changes_page"), "{plan}");
    assert!(!plan.contains("TEMP B-TREE"), "{plan}");
}
