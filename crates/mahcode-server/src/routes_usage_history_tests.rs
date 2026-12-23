use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use mahcode_core::SystemEvent;
use serde_json::Value;
use tower::ServiceExt;

use crate::AppState;
use crate::antigravity_quota::{BoxFuture, QuotaBucket, QuotaGroup, QuotaSnapshot};
use crate::automation_test_support::harness;
use crate::usage_overview::{
    ProviderUsage, UsageGroup, UsageHeadline, UsageHistory, UsageProviderId, UsageStatus,
    UsageWindow,
};

use super::{
    ProviderSnapshot, UsageRefreshLimiter, UsageSnapshotSource, detect_changed_providers,
    fingerprint_of, usage_routes_with,
};

struct StaticSource(HashMap<UsageProviderId, ProviderSnapshot>);

impl UsageSnapshotSource for StaticSource {
    fn fetch<'a>(
        &'a self,
        _state: &'a AppState,
        provider: UsageProviderId,
        _force: bool,
    ) -> BoxFuture<'a, ProviderSnapshot> {
        Box::pin(async move {
            self.0.get(&provider).cloned().unwrap_or_else(|| ProviderSnapshot {
                snapshot: QuotaSnapshot::unavailable(),
                configured: false,
                plan: None,
            })
        })
    }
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

fn claude_snapshot(remaining: f64) -> ProviderSnapshot {
    ProviderSnapshot {
        snapshot: QuotaSnapshot {
            available: true,
            groups: vec![QuotaGroup {
                display_name: "System default".to_string(),
                description: None,
                buckets: vec![QuotaBucket {
                    bucket_id: "5h".to_string(),
                    display_name: "5h".to_string(),
                    description: None,
                    window: "5h".to_string(),
                    remaining_fraction: remaining,
                    reset_time: Some("2026-12-23T06:00:00Z".to_string()),
                    multiplier: None,
                }],
            }],
            fetched_at: Some("2026-12-23T01:50:00Z".to_string()),
            stale: false,
            error: None,
            notes: Vec::new(),
        },
        configured: true,
        plan: None,
    }
}

#[tokio::test]
async fn history_route_records_on_get_and_validates_params() {
    let h = harness();
    let mut map = HashMap::new();
    map.insert(UsageProviderId::Claude, claude_snapshot(0.6));
    let source = Arc::new(StaticSource(map));
    let limiter = Arc::new(UsageRefreshLimiter::new());
    let router = usage_routes_with(source, limiter).with_state(h.state.clone());

    // GET /api/usage records a sample.
    let (status, _) = call(&router, Method::GET, "/api/usage").await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = call(&router, Method::GET, "/api/usage/history?provider=claude&window=5h").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let history: UsageHistory = serde_json::from_value(body).unwrap();
    assert_eq!(history.points.len(), 1);
    assert!((history.points[0].used_fraction - 0.4).abs() < 1e-9);

    // Invalid since -> 400.
    let (status, err) = call(
        &router,
        Method::GET,
        "/api/usage/history?provider=claude&window=5h&since=not-a-date",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"], "invalid_since");

    // Unknown provider -> 404.
    let (status, err) = call(
        &router,
        Method::GET,
        "/api/usage/history?provider=unknown&window=5h",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{err}");
    assert_eq!(err["error"], "unknown_provider");
}

#[tokio::test]
async fn manual_refresh_emits_usage_updated_event() {
    let h = harness();
    let mut rx = h.state.event_bus.subscribe();
    let mut map = HashMap::new();
    map.insert(UsageProviderId::Claude, claude_snapshot(0.6));
    let source = Arc::new(StaticSource(map));
    let limiter = Arc::new(UsageRefreshLimiter::new());
    let router = usage_routes_with(source, limiter).with_state(h.state.clone());

    let (status, _) = call(&router, Method::POST, "/api/usage/claude/refresh").await;
    assert_eq!(status, StatusCode::OK);

    let ev = rx.recv().await.expect("event published");
    assert_eq!(
        ev,
        SystemEvent::UsageUpdated {
            provider: "claude".to_string()
        }
    );

    // Rate-limited second refresh within 30 s must NOT emit UsageUpdated.
    let (status, _) = call(&router, Method::POST, "/api/usage/claude/refresh").await;
    assert_eq!(status, StatusCode::OK);
    assert!(rx.try_recv().is_err());

    // Refreshing an unconfigured provider must NOT emit UsageUpdated.
    let (status, _) = call(&router, Method::POST, "/api/usage/codex/refresh").await;
    assert_eq!(status, StatusCode::OK);
    assert!(rx.try_recv().is_err());
}

#[test]
fn poller_scheduling_respects_ws_clients_and_unavailable_backoff() {
    use std::time::{Duration, Instant};

    assert_eq!(super::poller_interval(true), Duration::from_secs(60));
    assert_eq!(super::poller_interval(false), Duration::from_secs(300));

    let t0 = Instant::now();
    // First poll is always due.
    assert!(super::should_poll_provider(None, false, None, t0));
    // Healthy provider is always due.
    assert!(super::should_poll_provider(
        Some(UsageStatus::Ok),
        true,
        Some(t0),
        t0 + Duration::from_secs(60)
    ));
    // Stale/failed provider WITH data is due.
    assert!(super::should_poll_provider(
        Some(UsageStatus::RefreshFailed),
        true,
        Some(t0),
        t0 + Duration::from_secs(60)
    ));
    // NotConfigured and empty RefreshFailed wait 10 minutes.
    assert!(!super::should_poll_provider(
        Some(UsageStatus::NotConfigured),
        false,
        Some(t0),
        t0 + Duration::from_secs(599)
    ));
    assert!(super::should_poll_provider(
        Some(UsageStatus::NotConfigured),
        false,
        Some(t0),
        t0 + Duration::from_secs(600)
    ));
    assert!(!super::should_poll_provider(
        Some(UsageStatus::RefreshFailed),
        false,
        Some(t0),
        t0 + Duration::from_secs(599)
    ));
    assert!(super::should_poll_provider(
        Some(UsageStatus::RefreshFailed),
        false,
        Some(t0),
        t0 + Duration::from_secs(600)
    ));
}

#[test]
fn usage_updated_serializes_to_contract_shape() {
    let ev = SystemEvent::UsageUpdated {
        provider: "opencode-go".to_string(),
    };
    let json = serde_json::to_value(&ev).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "type": "usage_updated",
            "provider": "opencode-go"
        })
    );
}

#[test]
fn detect_changed_providers_emits_only_on_change() {
    let make = |id: UsageProviderId, status: UsageStatus, used: f64| ProviderUsage {
        id,
        label: id.as_str().to_string(),
        plan: None,
        status,
        message: None,
        fetched_at: None,
        can_refresh: true,
        groups: vec![UsageGroup {
            label: "System default".to_string(),
            windows: vec![UsageWindow {
                id: "5h".to_string(),
                label: "5h".to_string(),
                used_fraction: used,
                resets_at: None,
                multiplier: None,
            }],
        }],
        headline: Some(UsageHeadline {
            group: "System default".to_string(),
            window_id: "5h".to_string(),
        }),
    };

    let initial = vec![
        make(UsageProviderId::Claude, UsageStatus::Ok, 0.4),
        make(UsageProviderId::Codex, UsageStatus::Ok, 0.2),
    ];
    let mut prev = HashMap::new();
    assert_eq!(
        detect_changed_providers(&prev, &initial),
        vec![UsageProviderId::Claude, UsageProviderId::Codex]
    );
    for u in &initial {
        prev.insert(u.id, fingerprint_of(u));
    }

    // Identical -> no emissions.
    assert!(detect_changed_providers(&prev, &initial).is_empty());

    // Only Claude's headline used_fraction changes, Codex stays same.
    let updated = vec![
        make(UsageProviderId::Claude, UsageStatus::Ok, 0.45),
        make(UsageProviderId::Codex, UsageStatus::Ok, 0.2),
    ];
    assert_eq!(
        detect_changed_providers(&prev, &updated),
        vec![UsageProviderId::Claude]
    );

    // Status change triggers emission even if fraction unchanged.
    let stale = vec![
        make(UsageProviderId::Claude, UsageStatus::Ok, 0.4),
        make(UsageProviderId::Codex, UsageStatus::Stale, 0.2),
    ];
    assert_eq!(
        detect_changed_providers(&prev, &stale),
        vec![UsageProviderId::Codex]
    );
}
