//! Tests for the OpenCode Go quota backend (`opencode_quota.rs`).

#![allow(clippy::type_complexity)]
use super::*;

use chrono::{DateTime, Datelike, TimeZone, Utc};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s).single().expect("valid time")
}

struct SharedClock(Arc<Mutex<DateTime<Utc>>>);

impl Clock for SharedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

struct ScriptedSource {
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<OpenCodeGoConfig>>>,
    results: Mutex<Vec<Result<(OpenCodeUsage, Vec<ModelEntry>), FetchFailure>>>,
}

#[allow(clippy::type_complexity)]
impl OpenCodeQuotaSource for ScriptedSource {
    fn fetch(&self, config: OpenCodeGoConfig) -> FetchResult<'_> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(config);
        let next = self.results.lock().unwrap().remove(0);
        Box::pin(async move { next })
    }
}

fn sample_usage() -> OpenCodeUsage {
    OpenCodeUsage {
        rolling: QuotaWindow {
            percent: 74,
            resets_at: "2026-11-17T12:59:37.000Z".to_string(),
        },
        weekly: QuotaWindow {
            percent: 31,
            resets_at: "2026-11-23T00:00:00.000Z".to_string(),
        },
        monthly: QuotaWindow {
            percent: 18,
            resets_at: "2026-12-13T18:33:07.000Z".to_string(),
        },
    }
}

fn sample_models() -> Vec<ModelEntry> {
    vec![ModelEntry {
        id: "glm-5.3-flash".to_string(),
        name: Some("GLM-5.3-Flash".to_string()),
        go: Some(ModelGoPlan {
            monthly_usage: Some(HashMap::from([
                ("go".to_string(), 60.0),
                ("go-plus".to_string(), 180.0),
                ("go-teams".to_string(), 65.0),
            ])),
        }),
    }]
}

#[test]
fn parses_live_usage_envelope() {
    let body = r#"{"usage":{"rolling":{"status":"ok","percent":74,"resetsAt":"2026-11-17T12:59:37.000Z"},"weekly":{"status":"ok","percent":31,"resetsAt":"2026-11-23T00:00:00.000Z"},"monthly":{"status":"ok","percent":18,"resetsAt":"2026-12-13T18:33:07.000Z"}}}"#;
    let envelope: UsageEnvelope = serde_json::from_str(body).expect("parses");
    assert_eq!(envelope.usage.monthly.percent, 18);
    assert_eq!(envelope.usage.rolling.percent, 74);
}

#[test]
fn monthly_window_start_subtracts_one_month() {
    let start = monthly_window_start("2026-12-13T18:33:07.000Z").expect("parses");
    assert_eq!(start.month(), 11);
    assert_eq!(start.year(), 2026);
}

#[test]
fn format_dollars_renders_two_decimals() {
    assert_eq!(format_dollars(11_950), "$0.00");
    assert_eq!(format_dollars(0), "$0.00");
    assert_eq!(format_dollars(1_200_000_000), "$1.20");
}

#[test]
fn model_cap_bucket_used_fraction() {
    let b = model_cap_bucket(3_000_000_000, 60_000_000_000);
    assert!((b.remaining_fraction - 0.95).abs() < 1e-9);
    assert_eq!(b.description.as_deref(), Some("$3.00 of $60.00 this month"));
}

#[test]
fn plan_cap_selection_falls_back_to_go() {
    let entry = &sample_models()[0];
    assert_eq!(plan_cap_dollars(entry, "go"), Some(60.0));
    assert_eq!(plan_cap_dollars(entry, "go-plus"), Some(180.0));
    assert_eq!(plan_cap_dollars(entry, "enterprise"), Some(60.0));
}

#[test]
fn parses_models_entry_with_name_and_plan_map() {
    let body = r#"{"data":[{"id":"glm-5.3-flash","name":"GLM-5.3-Flash","go":{"monthly_usage":{"go":60,"go-plus":180,"go-teams":65}}}]}"#;
    let envelope: ModelsEnvelope = serde_json::from_str(body).expect("parses");
    assert_eq!(envelope.data[0].name.as_deref(), Some("GLM-5.3-Flash"));
    assert_eq!(plan_cap_dollars(&envelope.data[0], "go-teams"), Some(65.0));
}

#[test]
fn parses_models_with_null_monthly_usage() {
    // Live `/models` has entries whose `go.monthly_usage` is null (no per-model cap).
    let body = r#"{"data":[{"id":"glm-5.3-flash","name":"GLM-5.3-Flash","go":{"monthly_usage":{"go":60}}},{"id":"beam-free","name":"Beam Free","go":{"featured":false,"monthly_usage":null}},{"id":"x"}]}"#;
    let envelope: ModelsEnvelope = serde_json::from_str(body).expect("null caps parse");
    assert_eq!(plan_cap_dollars(&envelope.data[0], "go"), Some(60.0));
    assert_eq!(plan_cap_dollars(&envelope.data[1], "go"), None);
    assert_eq!(plan_cap_dollars(&envelope.data[2], "go"), None);
}

#[test]
fn urls_append_paths_exactly_once() {
    for base in ["https://opencode.ai/zen/go/v1", "https://opencode.ai/zen/go/v1/"] {
        let cfg = OpenCodeGoConfig { base_url: base.into(), api_key: "k".into(), plan: "go".into() };
        assert_eq!(cfg.usage_url(), "https://opencode.ai/zen/go/v1/usage");
        assert_eq!(cfg.models_url(), "https://opencode.ai/zen/go/v1/models");
    }
}

#[test]
fn model_ids_normalise_to_bare_and_full() {
    for id in ["opencode-go/glm-5.3-flash#high", "glm-5.3-flash", "opencode-go/glm-5.3-flash"] {
        let (bare, full) = normalize_model_id(id);
        assert_eq!(bare, "glm-5.3-flash", "{id}");
        assert_eq!(full, "opencode-go/glm-5.3-flash", "{id}");
    }
}

#[test]
fn monthly_window_start_is_exact() {
    let start = monthly_window_start("2026-12-13T18:33:07Z").expect("parses");
    assert_eq!(start, utc(2026, 11, 13, 18, 33, 7));
}

fn test_config() -> OpenCodeGoConfig {
    OpenCodeGoConfig { base_url: DEFAULT_BASE_URL.into(), api_key: "sk-test".into(), plan: "go".into() }
}

fn cache_with(
    results: Vec<Result<(OpenCodeUsage, Vec<ModelEntry>), FetchFailure>>,
) -> (OpenCodeQuotaCache, Arc<Mutex<DateTime<Utc>>>, Arc<AtomicUsize>) {
    let now = Arc::new(Mutex::new(utc(2026, 11, 16, 12, 0, 0)));
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let source = ScriptedSource { calls: calls.clone(), seen, results: Mutex::new(results) };
    let cache = OpenCodeQuotaCache::with_parts(SharedClock(now.clone()), source);
    (cache, now, calls)
}

#[tokio::test]
async fn cache_serves_fresh_within_ttl_then_refetches() {
    let (cache, now, calls) = cache_with(vec![
        Ok((sample_usage(), sample_models())),
        Ok((sample_usage(), sample_models())),
    ]);
    let first = cache.get_with_model(&crate::db::Database::open_in_memory().expect("db"), None, Some(test_config())).await;
    assert!(first.available && !first.stale);
    *now.lock().unwrap() = utc(2026, 11, 16, 12, 1, 59);
    cache.get_with_model(&crate::db::Database::open_in_memory().expect("db"), None, Some(test_config())).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    *now.lock().unwrap() = utc(2026, 11, 16, 12, 2, 0);
    cache.get_with_model(&crate::db::Database::open_in_memory().expect("db"), None, Some(test_config())).await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn cache_serves_stale_after_failed_refetch() {
    let (cache, now, _calls) = cache_with(vec![
        Ok((sample_usage(), sample_models())),
        Err("rate limited".into()),
    ]);
    let first = cache.get_with_model(&crate::db::Database::open_in_memory().expect("db"), None, Some(test_config())).await;
    assert!(first.available && !first.stale);
    *now.lock().unwrap() = utc(2026, 11, 16, 12, 2, 5);
    let second = cache.get_with_model(&crate::db::Database::open_in_memory().expect("db"), None, Some(test_config())).await;
    assert!(second.available && second.stale);
}

#[tokio::test]
async fn cache_unavailable_without_config() {
    let (cache, _now, calls) = cache_with(vec![]);
    let db = crate::db::Database::open_in_memory().expect("db");
    let snap = cache.get_with_model(&db, None, None).await;
    assert!(!snap.available);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn config_reaches_the_source() {
    let now = Arc::new(Mutex::new(utc(2026, 11, 16, 12, 0, 0)));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let source = ScriptedSource {
        calls: Arc::new(AtomicUsize::new(0)),
        seen: seen.clone(),
        results: Mutex::new(vec![Ok((sample_usage(), sample_models()))]),
    };
    let cache = OpenCodeQuotaCache::with_parts(SharedClock(now), source);
    let db = crate::db::Database::open_in_memory().expect("db");
    cache.get_with_model(&db, None, Some(test_config())).await;
    assert_eq!(*seen.lock().unwrap(), vec![test_config()]);
}

#[tokio::test]
async fn model_cap_group_sums_window_charges_for_full_id() {
    let (cache, _now, _calls) = cache_with(vec![Ok((sample_usage(), sample_models()))]);
    let db = crate::db::Database::open_in_memory().expect("db");
    let inside = utc(2026, 11, 14, 0, 0, 0).timestamp_micros();
    let before = utc(2026, 11, 13, 18, 33, 6).timestamp_micros();
    db.insert_charge_at("opencode-go", "opencode-go/glm-5.3-flash", 1_000_000_000, inside);
    db.insert_charge_at("opencode-go", "opencode-go/glm-5.3-flash", 250_000_000, inside);
    db.insert_charge_at("opencode-go", "opencode-go/glm-5.3-flash", 9_000_000_000, before);
    db.insert_charge_at("opencode-go", "opencode-go/kimi-k3", 7_000_000_000, inside);
    for model in ["opencode-go/glm-5.3-flash#high", "glm-5.3-flash"] {
        let snap = cache.get_with_model(&db, Some(model), Some(test_config())).await;
        assert!(snap.available, "{model}");
        let names: Vec<_> = snap.groups.iter().map(|g| g.display_name.as_str()).collect();
        assert_eq!(names, ["OpenCode Go", "GLM-5.3-Flash"], "{model}");
        let bucket = &snap.groups[1].buckets[0];
        assert_eq!(bucket.display_name, "Monthly model cap");
        assert_eq!(bucket.description.as_deref(), Some("$1.25 of $60.00 this month"), "{model}");
    }
}

#[tokio::test]
async fn get_with_model_force_refetches_inside_ttl() {
    let (cache, _now, calls) = cache_with(vec![
        Ok((sample_usage(), sample_models())),
        Ok((sample_usage(), sample_models())),
    ]);
    let db = crate::db::Database::open_in_memory().expect("db");

    let first = cache.get_with_model_force(&db, None, Some(test_config()), false).await;
    assert!(first.available);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Within TTL and force=false -> cached, no fetch.
    let cached = cache.get_with_model_force(&db, None, Some(test_config()), false).await;
    assert!(cached.available);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Within TTL and force=true -> bypasses TTL and refetches.
    let forced = cache.get_with_model_force(&db, None, Some(test_config()), true).await;
    assert!(forced.available);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
