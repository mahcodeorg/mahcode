use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use serde_json::Value;
use tower::ServiceExt;

use crate::AppState;
use crate::antigravity_quota::{BoxFuture, QuotaBucket, QuotaGroup, QuotaSnapshot};
use crate::automation_test_support::harness;
use crate::usage_overview::{ProviderUsage, UsageOverview, UsageProviderId, UsageStatus};

use super::{
    ProviderSnapshot, UsageRefreshLimiter, UsageSnapshotSource, usage_routes_with,
};

struct MockSource {
    calls: Mutex<Vec<(UsageProviderId, bool)>>,
    cached: HashMap<UsageProviderId, ProviderSnapshot>,
    refreshed: HashMap<UsageProviderId, ProviderSnapshot>,
}

impl UsageSnapshotSource for MockSource {
    fn fetch<'a>(
        &'a self,
        _state: &'a AppState,
        provider: UsageProviderId,
        force: bool,
    ) -> BoxFuture<'a, ProviderSnapshot> {
        Box::pin(async move {
            self.calls.lock().unwrap().push((provider, force));
            if force {
                if let Some(snap) = self.refreshed.get(&provider) {
                    return snap.clone();
                }
            }
            self.cached
                .get(&provider)
                .cloned()
                .unwrap_or_else(|| ProviderSnapshot {
                    snapshot: QuotaSnapshot::unavailable(),
                    configured: false,
                    plan: None,
                })
        })
    }
}

fn snap_with(window: &str, remaining: f64, fetched_at: &str) -> QuotaSnapshot {
    QuotaSnapshot {
        available: true,
        groups: vec![QuotaGroup {
            display_name: "System default".to_string(),
            description: None,
            buckets: vec![QuotaBucket {
                bucket_id: window.to_string(),
                display_name: window.to_string(),
                description: None,
                window: window.to_string(),
                remaining_fraction: remaining,
                reset_time: Some("2026-12-23T06:00:00Z".to_string()),
                multiplier: None,
            }],
        }],
        fetched_at: Some(fetched_at.to_string()),
        stale: false,
        error: None,
        notes: Vec::new(),
    }
}

fn test_router(source: Arc<MockSource>, limiter: Arc<UsageRefreshLimiter>) -> Router {
    let h = harness();
    usage_routes_with(source, limiter).with_state(h.state.clone())
}

async fn call(router: &Router, method: Method, path: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn get_usage_returns_all_four_providers_in_contract_shape() {
    let mut cached = HashMap::new();
    cached.insert(
        UsageProviderId::Claude,
        ProviderSnapshot {
            snapshot: snap_with("5h", 0.58, "2026-12-23T01:50:00Z"),
            configured: true,
            plan: None,
        },
    );
    cached.insert(
        UsageProviderId::Codex,
        ProviderSnapshot {
            snapshot: snap_with("weekly", 0.75, "2026-12-23T01:50:00Z"),
            configured: true,
            plan: Some("plus".to_string()),
        },
    );
    cached.insert(
        UsageProviderId::Antigravity,
        ProviderSnapshot {
            snapshot: snap_with("5h", 0.15, "2026-12-23T01:50:00Z"),
            configured: true,
            plan: None,
        },
    );
    cached.insert(
        UsageProviderId::OpenCodeGo,
        ProviderSnapshot {
            snapshot: QuotaSnapshot::unavailable_with_error(
                "no OpenCode Go provider configured".to_string(),
            ),
            configured: false,
            plan: None,
        },
    );

    let source = Arc::new(MockSource {
        calls: Mutex::new(Vec::new()),
        cached,
        refreshed: HashMap::new(),
    });
    let limiter = Arc::new(UsageRefreshLimiter::new());
    let router = test_router(Arc::clone(&source), limiter);

    let (status, body) = call(&router, Method::GET, "/api/usage").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let overview: UsageOverview = serde_json::from_value(body).expect("valid UsageOverview");
    assert_eq!(overview.providers.len(), 4);
    assert_eq!(overview.providers[0].id, UsageProviderId::Claude);
    assert_eq!(overview.providers[0].status, UsageStatus::Ok);
    assert_eq!(overview.providers[1].id, UsageProviderId::Codex);
    assert_eq!(overview.providers[1].plan.as_deref(), Some("Plus"));
    assert_eq!(overview.providers[2].id, UsageProviderId::Antigravity);
    assert_eq!(overview.providers[3].id, UsageProviderId::OpenCodeGo);
    assert_eq!(overview.providers[3].status, UsageStatus::NotConfigured);
    assert!(!overview.providers[3].can_refresh);

    // GET /api/usage never forces a refresh.
    let calls = source.calls.lock().unwrap();
    assert!(calls.iter().all(|(_, force)| !*force));
}

#[tokio::test]
async fn unknown_provider_refresh_returns_404_json() {
    let source = Arc::new(MockSource {
        calls: Mutex::new(Vec::new()),
        cached: HashMap::new(),
        refreshed: HashMap::new(),
    });
    let limiter = Arc::new(UsageRefreshLimiter::new());
    let router = test_router(source, limiter);

    let (status, body) = call(&router, Method::POST, "/api/usage/unknown/refresh").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"], "unknown_provider");
}

#[tokio::test]
async fn refresh_limiter_returns_cached_within_30s_and_refreshes_after() {
    let mut cached = HashMap::new();
    cached.insert(
        UsageProviderId::Claude,
        ProviderSnapshot {
            snapshot: snap_with("5h", 0.5, "2026-12-23T01:00:00Z"),
            configured: true,
            plan: None,
        },
    );
    let mut refreshed = HashMap::new();
    refreshed.insert(
        UsageProviderId::Claude,
        ProviderSnapshot {
            snapshot: snap_with("5h", 0.2, "2026-12-23T01:01:00Z"),
            configured: true,
            plan: None,
        },
    );

    let source = Arc::new(MockSource {
        calls: Mutex::new(Vec::new()),
        cached,
        refreshed,
    });

    let base = Instant::now();
    let now = Arc::new(Mutex::new(base));
    let clock_now = Arc::clone(&now);
    let limiter = Arc::new(UsageRefreshLimiter::with_clock(Arc::new(move || {
        *clock_now.lock().unwrap()
    })));
    let router = test_router(Arc::clone(&source), limiter);

    // First refresh at t=0 -> forced.
    let (status, body) = call(&router, Method::POST, "/api/usage/claude/refresh").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first: ProviderUsage = serde_json::from_value(body).unwrap();
    assert_eq!(first.fetched_at.as_deref(), Some("2026-12-23T01:01:00Z"));

    // Second refresh at t=10s -> within 30s cooldown, returns cached with 200.
    *now.lock().unwrap() = base + Duration::from_secs(10);
    let (status, body) = call(&router, Method::POST, "/api/usage/claude/refresh").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let second: ProviderUsage = serde_json::from_value(body).unwrap();
    assert_eq!(second.fetched_at.as_deref(), Some("2026-12-23T01:00:00Z"));

    // Third refresh at t=31s -> outside cooldown, forced again.
    *now.lock().unwrap() = base + Duration::from_secs(31);
    let (status, body) = call(&router, Method::POST, "/api/usage/claude/refresh").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let third: ProviderUsage = serde_json::from_value(body).unwrap();
    assert_eq!(third.fetched_at.as_deref(), Some("2026-12-23T01:01:00Z"));

    let calls = source.calls.lock().unwrap();
    assert_eq!(
        *calls,
        vec![
            (UsageProviderId::Claude, true),
            (UsageProviderId::Claude, false),
            (UsageProviderId::Claude, true),
        ]
    );
}

#[tokio::test]
async fn refresh_all_respects_per_provider_cooldown() {
    let mut cached = HashMap::new();
    cached.insert(
        UsageProviderId::Claude,
        ProviderSnapshot {
            snapshot: snap_with("5h", 0.5, "2026-12-23T01:00:00Z"),
            configured: true,
            plan: None,
        },
    );
    let mut refreshed = HashMap::new();
    refreshed.insert(
        UsageProviderId::Claude,
        ProviderSnapshot {
            snapshot: snap_with("5h", 0.1, "2026-12-23T01:05:00Z"),
            configured: true,
            plan: None,
        },
    );

    let source = Arc::new(MockSource {
        calls: Mutex::new(Vec::new()),
        cached,
        refreshed,
    });
    let base = Instant::now();
    let now = Arc::new(Mutex::new(base));
    let clock_now = Arc::clone(&now);
    let limiter = Arc::new(UsageRefreshLimiter::with_clock(Arc::new(move || {
        *clock_now.lock().unwrap()
    })));
    let router = test_router(Arc::clone(&source), limiter);

    // Refresh only claude at t=0.
    let (status, _) = call(&router, Method::POST, "/api/usage/claude/refresh").await;
    assert_eq!(status, StatusCode::OK);

    // Refresh all at t=5s -> claude is cached (force=false), others are forced (force=true).
    *now.lock().unwrap() = base + Duration::from_secs(5);
    let (status, body) = call(&router, Method::POST, "/api/usage/refresh").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let overview: UsageOverview = serde_json::from_value(body).unwrap();
    assert_eq!(overview.providers[0].fetched_at.as_deref(), Some("2026-12-23T01:00:00Z"));

    let calls = source.calls.lock().unwrap();
    let refresh_all_calls = &calls[1..];
    assert_eq!(refresh_all_calls.len(), 4);
    assert!(refresh_all_calls.contains(&(UsageProviderId::Claude, false)));
    assert!(refresh_all_calls.contains(&(UsageProviderId::Codex, true)));
    assert!(refresh_all_calls.contains(&(UsageProviderId::Antigravity, true)));
    assert!(refresh_all_calls.contains(&(UsageProviderId::OpenCodeGo, true)));
}
