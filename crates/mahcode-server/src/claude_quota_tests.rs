use super::*;

use chrono::TimeZone;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn utc(h: u32, mi: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 16, h, mi, s).single().expect("valid time")
}

struct SharedClock(Arc<Mutex<DateTime<Utc>>>);

impl Clock for SharedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

struct ScriptedSource {
    calls: Arc<AtomicUsize>,
    results: Mutex<Vec<Result<QuotaSummary, String>>>,
}

impl ClaudeUsageSource for ScriptedSource {
    fn fetch(&self, _now: DateTime<Utc>) -> BoxFuture<'_, Result<QuotaSummary, String>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let next = self.results.lock().unwrap().remove(0);
        Box::pin(async move { next })
    }
}

const SAMPLE: &str = r#"{
  "five_hour": {"utilization": 58.0},
  "limits": [
    {"kind":"session","group":"session","percent":58,"resets_at":"2026-11-16T19:40:00+00:00","scope":null},
    {"kind":"weekly_all","group":"weekly","percent":49,"resets_at":"2026-11-21T01:00:00+00:00","scope":null},
    {"kind":"weekly_scoped","group":"weekly","percent":0,"resets_at":"2026-11-21T01:00:00+00:00",
     "scope":{"model":{"id":null,"display_name":"Fable"},"surface":null}}
  ]
}"#;

fn sample_summary() -> QuotaSummary {
    summary_from_usage(serde_json::from_str(SAMPLE).expect("sample parses"))
}

#[test]
fn maps_limits_into_groups_and_buckets() {
    let summary = sample_summary();
    assert_eq!(summary.groups.len(), 2);
    let all = &summary.groups[0];
    assert_eq!(all.display_name, "All models");
    assert_eq!(all.buckets.len(), 2);
    assert_eq!(all.buckets[0].window, "5h");
    assert!((all.buckets[0].remaining_fraction - 0.42).abs() < 1e-9);
    assert_eq!(all.buckets[0].reset_time.as_deref(), Some("2026-11-16T19:40:00+00:00"));
    assert_eq!(all.buckets[1].window, "weekly");
    assert!((all.buckets[1].remaining_fraction - 0.51).abs() < 1e-9);
    let fable = &summary.groups[1];
    assert_eq!(fable.display_name, "Fable only");
    assert_eq!(fable.buckets[0].window, "weekly");
    assert!((fable.buckets[0].remaining_fraction - 1.0).abs() < 1e-9);
}

#[test]
fn missing_limits_yields_empty_summary() {
    let summary = summary_from_usage(serde_json::from_str("{}").unwrap());
    assert!(summary.groups.is_empty());
}

#[test]
fn over_100_percent_clamps_to_zero_remaining() {
    let json = r#"{"limits":[{"kind":"session","group":"session","percent":130}]}"#;
    let summary = summary_from_usage(serde_json::from_str(json).unwrap());
    assert_eq!(summary.groups[0].buckets[0].remaining_fraction, 0.0);
}

#[test]
fn token_accepts_valid_and_rejects_expired_or_missing() {
    let now = utc(12, 0, 0);
    let future = now.timestamp_millis() + 60_000;
    let past = now.timestamp_millis() - 1;
    let ok = format!(r#"{{"claudeAiOauth":{{"accessToken":"tok","expiresAt":{future}}}}}"#);
    assert_eq!(token_from_credentials(&ok, now).unwrap(), "tok");
    let expired = format!(r#"{{"claudeAiOauth":{{"accessToken":"tok","expiresAt":{past}}}}}"#);
    assert!(token_from_credentials(&expired, now).unwrap_err().contains("expired"));
    assert!(token_from_credentials("{}", now).is_err());
    assert!(token_from_credentials("not json", now).is_err());
}

#[test]
fn token_errors_never_echo_the_token() {
    let now = utc(12, 0, 0);
    let past = now.timestamp_millis() - 1;
    let json = format!(r#"{{"claudeAiOauth":{{"accessToken":"sk-secret","expiresAt":{past}}}}}"#);
    assert!(!token_from_credentials(&json, now).unwrap_err().contains("sk-secret"));
}

fn cache_with(results: Vec<Result<QuotaSummary, String>>) -> (ClaudeQuotaCache, Arc<Mutex<DateTime<Utc>>>, Arc<AtomicUsize>) {
    let now = Arc::new(Mutex::new(utc(12, 0, 0)));
    let calls = Arc::new(AtomicUsize::new(0));
    let cache = ClaudeQuotaCache::with_parts(
        SharedClock(now.clone()),
        ScriptedSource { calls: calls.clone(), results: Mutex::new(results) },
    );
    (cache, now, calls)
}

#[tokio::test]
async fn cache_serves_fresh_within_ttl_then_refetches() {
    let (cache, now, calls) = cache_with(vec![Ok(sample_summary()), Ok(sample_summary())]);
    let first = cache.get().await;
    assert!(first.available && !first.stale);
    *now.lock().unwrap() = utc(12, 0, 59);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    *now.lock().unwrap() = utc(12, 1, 0);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn cache_falls_back_to_stale_on_error() {
    let (cache, now, _) = cache_with(vec![Ok(sample_summary()), Err("boom".into())]);
    cache.get().await;
    *now.lock().unwrap() = utc(12, 2, 0);
    let snap = cache.get().await;
    assert!(snap.available && snap.stale);
    assert_eq!(snap.groups.len(), 2);
}

#[tokio::test]
async fn cache_rate_limits_failures_without_data() {
    let (cache, now, calls) = cache_with(vec![Err("no creds".into()), Err("no creds".into())]);
    let snap = cache.get().await;
    assert!(!snap.available);
    assert_eq!(snap.error.as_deref(), Some("no creds"));
    *now.lock().unwrap() = utc(12, 0, 20);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    *now.lock().unwrap() = utc(12, 0, 30);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
