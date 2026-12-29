use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json};
use axum::routing::get;
use axum::Router;
use chrono::{TimeDelta, Utc};
use serde::Deserialize;
use serde_json::json;
use tempfile::TempDir;
use tokio::net::TcpListener;

use super::*;
use crate::db::Database;

#[derive(Clone)]
struct FakeState {
    calls: Arc<AtomicUsize>,
    mode: Arc<std::sync::RwLock<FakeMode>>,
    expected_key: Arc<String>,
}

#[derive(Clone)]
enum FakeMode {
    Paginated,
    ServerError,
    RateLimited(u64),
}

#[derive(Deserialize)]
struct PageQuery {
    page: Option<u32>,
}

async fn fake_free_models(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Query(q): Query<PageQuery>,
) -> impl IntoResponse {
    st.calls.fetch_add(1, Ordering::SeqCst);
    let key = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if key != st.expected_key.as_str() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "bad key"}))).into_response();
    }

    let mode = st.mode.read().unwrap().clone();
    match mode {
        FakeMode::ServerError => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "boom"})),
        )
            .into_response(),
        FakeMode::RateLimited(retry_after) => (
            StatusCode::TOO_MANY_REQUESTS,
            [(axum::http::header::RETRY_AFTER, retry_after.to_string())],
            Json(json!({"error": "rate limited"})),
        )
            .into_response(),
        FakeMode::Paginated => {
            let page = q.page.unwrap_or(1);
            if page == 1 {
                Json(json!({
                    "tier": "free",
                    "intelligence_index_version": "5.1",
                    "pagination": { "page": 1, "page_size": 1, "total_pages": 2, "has_more": true },
                    "data": [{
                        "id": "1",
                        "slug": "claude-opus-4-6",
                        "name": "Claude Opus 4.6",
                        "model_creator": { "name": "Anthropic", "color": "#d97757" },
                        "release_date": "2026-02-01",
                        "evaluations": {
                            "artificial_analysis_intelligence_index": 54.2,
                            "artificial_analysis_coding_index": 51.0,
                            "artificial_analysis_agentic_index": null
                        },
                        "performance": {
                            "median_output_tokens_per_second": 72.5,
                            "median_time_to_first_token_seconds": 0.42
                        },
                        "pricing": {
                            "price_1m_input_tokens": 15.0,
                            "price_1m_output_tokens": 75.0
                        }
                    }]
                }))
                .into_response()
            } else {
                Json(json!({
                    "tier": "free",
                    "pagination": { "page": 2, "page_size": 1, "total_pages": 2, "has_more": false },
                    "data": [{
                        "id": "2",
                        "slug": "gpt-5-mini",
                        "name": "GPT-5 Mini",
                        "model_creator": null,
                        "release_date": null,
                        "evaluations": null,
                        "performance": null,
                        "pricing": null
                    }]
                }))
                .into_response()
            }
        }
    }
}

async fn start_fake_server(expected_key: &str) -> (String, FakeState) {
    let state = FakeState {
        calls: Arc::new(AtomicUsize::new(0)),
        mode: Arc::new(std::sync::RwLock::new(FakeMode::Paginated)),
        expected_key: Arc::new(expected_key.to_string()),
    };
    let app = Router::new()
        .route("/api/v2/language/models/free", get(fake_free_models))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), state)
}

fn test_db(dir: &TempDir) -> Database {
    Database::open(dir.path().join("test.db")).unwrap()
}

#[tokio::test]
async fn disabled_when_no_key_and_global_key_defaults_off() {
    let dir = TempDir::new().unwrap();
    let db = test_db(&dir);
    let (base_url, fake) = start_fake_server("secret-global-key").await;

    let svc = ModelStatsService::new(dir.path().join("ms"), base_url.clone(), Some(None));
    let resp = svc.response(&db).await;
    assert!(!resp.enabled);
    assert_eq!(resp.key_source, KeySource::None);
    assert!(!resp.has_settings_key);
    assert!(!resp.has_global_key);
    assert_eq!(resp.refresh_interval, RefreshInterval::SixHours);
    assert!(resp.models.is_empty());
    assert!(svc.refresh_now(&db).await.is_err());

    // Global key present -> still off by default until switched on.
    let svc_global = ModelStatsService::new(
        dir.path().join("ms"),
        base_url,
        Some(Some("secret-global-key".to_string())),
    );
    let resp = svc_global.response(&db).await;
    assert!(!resp.enabled);
    assert_eq!(resp.key_source, KeySource::Global);
    assert!(!resp.has_settings_key);
    assert!(resp.has_global_key);
    assert!(resp.models.is_empty());

    // Switch on via settings.
    let (resp, should_refresh) = svc_global
        .update_settings(&db, json!({ "enabled": true }))
        .await
        .unwrap();
    assert!(resp.enabled);
    assert!(should_refresh);

    let resp = svc_global.refresh_now(&db).await.unwrap();
    assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
    assert_eq!(resp.models.len(), 2);
    assert_eq!(resp.models[0].slug, "claude-opus-4-6");
    assert_eq!(resp.models[0].intelligence_index, Some(54.2));
    assert_eq!(resp.models[1].slug, "gpt-5-mini");
    assert_eq!(resp.models[1].intelligence_index, None);
}

#[tokio::test]
async fn settings_key_is_write_only_and_enables_stats() {
    let dir = TempDir::new().unwrap();
    let db = test_db(&dir);
    let (base_url, _) = start_fake_server("my-settings-secret").await;
    let svc = ModelStatsService::new(dir.path().join("ms"), base_url, Some(None));

    let (resp, should_refresh) = svc
        .update_settings(
            &db,
            json!({ "api_key": "my-settings-secret", "refresh_interval": "12h" }),
        )
        .await
        .unwrap();
    assert!(resp.enabled);
    assert!(should_refresh);
    assert_eq!(resp.key_source, KeySource::Settings);
    assert!(resp.has_settings_key);
    assert_eq!(resp.refresh_interval, RefreshInterval::TwelveHours);

    let serialized = serde_json::to_string(&resp).unwrap();
    assert!(!serialized.contains("my-settings-secret"));
    let debug_key = format!("{:?}", svc.resolve_key());
    assert!(!debug_key.contains("my-settings-secret"));

    let resp = svc.refresh_now(&db).await.unwrap();
    assert_eq!(resp.models.len(), 2);

    // Clear the settings key.
    let (resp, _) = svc
        .update_settings(&db, json!({ "api_key": "" }))
        .await
        .unwrap();
    assert!(!resp.enabled);
    assert_eq!(resp.key_source, KeySource::None);
    assert!(!resp.has_settings_key);
    assert!(resp.models.is_empty());
}

#[tokio::test]
async fn validation_rejects_bad_interval_and_control_chars_in_key() {
    let dir = TempDir::new().unwrap();
    let db = test_db(&dir);
    let svc = ModelStatsService::new(dir.path().join("ms"), "http://127.0.0.1:1".into(), Some(None));

    assert!(
        svc.update_settings(&db, json!({ "refresh_interval": "5m" }))
            .await
            .is_err()
    );
    assert!(
        svc.update_settings(&db, json!({ "api_key": "bad\nkey" }))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn keeps_last_good_data_on_error_and_respects_429_and_disk_cache() {
    let dir = TempDir::new().unwrap();
    let db = test_db(&dir);
    let (base_url, fake) = start_fake_server("k-1").await;
    let ms_dir = dir.path().join("ms");

    let svc = ModelStatsService::new(ms_dir.clone(), base_url.clone(), Some(None));
    svc.update_settings(&db, json!({ "api_key": "k-1" }))
        .await
        .unwrap();
    let ok_resp = svc.refresh_now(&db).await.unwrap();
    assert_eq!(ok_resp.models.len(), 2);
    assert!(ok_resp.last_error.is_none());
    let first_fetched = ok_resp.fetched_at.unwrap();

    // Restart from disk cache: should not be due yet.
    let restarted = ModelStatsService::new(ms_dir.clone(), base_url, Some(None));
    let calls_before = fake.calls.load(Ordering::SeqCst);
    restarted
        .refresh_if_due(&db, first_fetched + TimeDelta::minutes(10))
        .await
        .unwrap();
    assert_eq!(fake.calls.load(Ordering::SeqCst), calls_before);

    // Upstream 500 keeps last good data and reports error.
    *fake.mode.write().unwrap() = FakeMode::ServerError;
    let err_resp = restarted.refresh_now(&db).await.unwrap();
    assert_eq!(err_resp.models.len(), 2);
    assert_eq!(err_resp.fetched_at, Some(first_fetched));
    assert!(err_resp.last_error.as_deref().unwrap_or("").contains("500"));

    // Upstream 429 sets backoff next_refresh_at.
    *fake.mode.write().unwrap() = FakeMode::RateLimited(120);
    let rl_resp = restarted.refresh_now(&db).await.unwrap();
    assert_eq!(rl_resp.models.len(), 2);
    assert!(rl_resp.last_error.as_deref().unwrap_or("").contains("429"));
    assert!(rl_resp.next_refresh_at.unwrap() > Utc::now() + TimeDelta::seconds(90));
}
