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
    results: Mutex<Vec<Result<QuotaSummary, FetchFailure>>>,
}

impl ClaudeUsageSource for ScriptedSource {
    fn fetch(&self, _now: DateTime<Utc>) -> BoxFuture<'_, Result<QuotaSummary, FetchFailure>> {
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

fn cache_with(results: Vec<Result<QuotaSummary, FetchFailure>>) -> (ClaudeQuotaCache, Arc<Mutex<DateTime<Utc>>>, Arc<AtomicUsize>) {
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
    *now.lock().unwrap() = utc(12, 1, 59);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    *now.lock().unwrap() = utc(12, 2, 0);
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


#[tokio::test]
async fn backs_off_after_failure_even_with_cached_data() {
    // ok, then fail: later polls inside the backoff must not refetch.
    let (cache, now, calls) = cache_with(vec![Ok(sample_summary()), Err("HTTP 429".into()), Ok(sample_summary())]);
    cache.get().await; // 12:00:00 ok
    *now.lock().unwrap() = utc(12, 2, 0);
    let stale = cache.get().await; // fails -> stale, backoff 30s
    assert!(stale.available && stale.stale);
    *now.lock().unwrap() = utc(12, 2, 20);
    assert!(cache.get().await.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "no refetch during backoff");
    *now.lock().unwrap() = utc(12, 2, 31);
    let fresh = cache.get().await;
    assert!(!fresh.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn retry_after_extends_backoff() {
    let failure = FetchFailure { message: "rate limited".into(), retry_after: Some(Duration::from_secs(300)) };
    let (cache, now, calls) = cache_with(vec![Err(failure), Ok(sample_summary())]);
    cache.get().await;
    *now.lock().unwrap() = utc(12, 4, 0);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "Retry-After 300s respected");
    *now.lock().unwrap() = utc(12, 5, 1);
    cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn backoff_doubles_and_caps() {
    assert_eq!(backoff_for(1, None), Duration::from_secs(30));
    assert_eq!(backoff_for(2, None), Duration::from_secs(60));
    assert_eq!(backoff_for(20, None), MAX_BACKOFF);
    assert_eq!(backoff_for(1, Some(Duration::from_secs(120))), Duration::from_secs(120));
}

#[tokio::test]
async fn persisted_snapshot_is_served_after_restart() {
    let dir = std::env::temp_dir().join(format!("mahcode-cq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cq.json");
    let (mut first, _, _) = cache_with(vec![Ok(sample_summary())]);
    first.persist_path = Some(path.clone());
    first.get().await;
    assert!(path.exists());

    // New process: the source fails (429) but the saved value is shown stale.
    let (mut second, now, _) = cache_with(vec![Err("HTTP 429".into())]);
    second.load_persisted(&path);
    *now.lock().unwrap() = utc(12, 10, 0);
    let snap = second.get().await;
    assert!(snap.available && snap.stale);
    assert_eq!(snap.groups.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

fn live_windows() -> Vec<RateLimitWindow> {
    vec![
        RateLimitWindow { name: "five_hour".into(), utilization: 0.62, resets_at: Some(1794936000) },
        RateLimitWindow { name: "seven_day".into(), utilization: 0.73, resets_at: Some(1795222800) },
        RateLimitWindow { name: "mystery".into(), utilization: 0.5, resets_at: None },
    ]
}

fn bucket<'a>(snap: &'a QuotaSnapshot, id: &str) -> &'a QuotaBucket {
    snap.groups.iter().flat_map(|g| g.buckets.iter()).find(|b| b.bucket_id == id).expect("bucket present")
}

#[tokio::test]
async fn live_windows_on_empty_cache_are_fresh() {
    let (cache, _, calls) = cache_with(vec![]);
    cache.record_live_windows(&live_windows()).await;
    let snap = cache.get().await;
    assert!(snap.available && !snap.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(snap.groups.len(), 1);
    assert_eq!(snap.groups[0].display_name, "All models");
    assert_eq!(snap.groups[0].buckets.len(), 2);
    let session = bucket(&snap, "session");
    assert!((session.remaining_fraction - 0.38).abs() < 1e-9);
    assert_eq!(session.window, "5h");
    assert_eq!(session.reset_time.as_deref(), Some("2026-11-17T17:20:00+00:00"));
    let weekly = bucket(&snap, "weekly_all");
    assert!((weekly.remaining_fraction - 0.27).abs() < 1e-9);
    assert_eq!(weekly.reset_time.as_deref(), Some("2026-11-21T01:00:00+00:00"));
}

#[tokio::test]
async fn live_windows_merge_into_http_snapshot_and_clear_backoff() {
    let (cache, now, calls) = cache_with(vec![Ok(sample_summary()), Err("HTTP 429".into())]);
    cache.get().await;
    *now.lock().unwrap() = utc(12, 5, 0);
    assert!(cache.get().await.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    cache.record_live_windows(&live_windows()).await;
    *now.lock().unwrap() = utc(12, 6, 0);
    let snap = cache.get().await;
    assert!(snap.available && !snap.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(snap.groups.len(), 2);
    assert!((bucket(&snap, "session").remaining_fraction - 0.38).abs() < 1e-9);
    assert!((bucket(&snap, "weekly_all").remaining_fraction - 0.27).abs() < 1e-9);
    let scoped = bucket(&snap, "weekly_scoped");
    assert!((scoped.remaining_fraction - 1.0).abs() < 1e-9);
    assert_eq!(snap.groups[1].display_name, "Fable only");
}

#[tokio::test]
async fn force_refresh_bypasses_ttl_but_respects_backoff() {
    let failure = FetchFailure { message: "HTTP 429".into(), retry_after: Some(Duration::from_secs(300)) };
    let (cache, now, calls) = cache_with(vec![Ok(sample_summary()), Err(failure), Ok(sample_summary())]);
    // 12:00:00 ok
    assert!(!cache.get().await.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // 12:00:30 normal get hits TTL
    *now.lock().unwrap() = utc(12, 0, 30);
    assert!(!cache.get_with_force(false).await.stale);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // 12:00:30 force bypasses TTL -> triggers fetch which fails with 429 + Retry-After 300s
    let stale = cache.get_with_force(true).await;
    assert!(stale.available && stale.stale);
    assert_eq!(stale.error.as_deref(), Some("HTTP 429"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // 12:02:00 force MUST still respect Retry-After backoff
    *now.lock().unwrap() = utc(12, 2, 0);
    let backed_off = cache.get_with_force(true).await;
    assert!(backed_off.available && backed_off.stale);
    assert_eq!(backed_off.error.as_deref(), Some("HTTP 429"));
    assert_eq!(calls.load(Ordering::SeqCst), 2, "force must not bypass 429 backoff");

    // 12:05:31 backoff elapsed -> force fetches again
    *now.lock().unwrap() = utc(12, 5, 31);
    let recovered = cache.get_with_force(true).await;
    assert!(recovered.available && !recovered.stale);
    assert!(recovered.error.is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn stale_snapshot_preserves_error_reason() {
    let (cache, now, _) = cache_with(vec![
        Ok(sample_summary()),
        Err("Claude OAuth token expired; run `claude` to refresh".into()),
    ]);
    cache.get().await;
    *now.lock().unwrap() = utc(12, 2, 0);
    let snap = cache.get().await;
    assert!(snap.available && snap.stale);
    assert_eq!(snap.error.as_deref(), Some("Claude OAuth token expired; run `claude` to refresh"));
    assert!(snap.fetched_at.is_some());
}

#[test]
fn background_probe_decision_respects_backoff_age_and_past_reset() {
    let now = utc(12, 0, 0);
    // No snapshot and no backoff -> probe
    assert!(should_background_probe(None, None, now));
    // Active backoff -> never probe
    assert!(!should_background_probe(None, Some(utc(12, 1, 0)), now));

    let healthy = sample_summary();
    // Fresh snapshot (5m old), no exhausted past-reset bucket -> skip
    assert!(!should_background_probe(Some((&healthy, utc(11, 55, 0))), None, now));
    // Snapshot >= 10m old -> probe
    assert!(should_background_probe(Some((&healthy, utc(11, 50, 0))), None, now));
    // Backing off even when stale -> skip
    assert!(!should_background_probe(Some((&healthy, utc(11, 40, 0))), Some(utc(12, 2, 0)), now));

    // Exhausted bucket with reset in the past (even if fetched 2m ago) -> probe
    let exhausted_past = summary_from_usage(serde_json::from_str(r#"{
      "limits": [
        {"kind":"session","group":"session","percent":100,"resets_at":"2026-11-16T11:59:00+00:00"}
      ]
    }"#).unwrap());
    assert!(should_background_probe(Some((&exhausted_past, utc(11, 58, 0))), None, now));

    // Exhausted bucket with reset 5m in the future -> skip
    let exhausted_future = summary_from_usage(serde_json::from_str(r#"{
      "limits": [
        {"kind":"session","group":"session","percent":100,"resets_at":"2026-11-16T12:05:00+00:00"}
      ]
    }"#).unwrap());
    assert!(!should_background_probe(Some((&exhausted_future, utc(11, 58, 0))), None, now));
}

#[tokio::test]
async fn probe_if_due_fetches_when_stale_and_skips_during_backoff() {
    let (cache, now, calls) = cache_with(vec![
        Ok(sample_summary()),
        Err("HTTP 429".into()),
        Ok(sample_summary()),
    ]);
    assert!(cache.probe_if_due().await);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Within 10m and healthy -> skip
    *now.lock().unwrap() = utc(12, 5, 0);
    assert!(!cache.probe_if_due().await);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // At 10m -> probe fails -> backoff 30s
    *now.lock().unwrap() = utc(12, 10, 0);
    assert!(cache.probe_if_due().await);
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // During backoff -> skip
    *now.lock().unwrap() = utc(12, 10, 15);
    assert!(!cache.probe_if_due().await);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn parses_extra_usage_multiplier_and_unknown_fields_safely() {
    let json = r#"{
      "unknown_top_level": {"foo": "bar"},
      "extra_usage": {
        "is_enabled": true,
        "utilization": 42.4,
        "resets_at": "2026-12-01T00:00:00+00:00",
        "unexpected_field": 123
      },
      "limits": [
        {
          "kind": "session",
          "group": "session",
          "percent": 25,
          "multiplier": 2,
          "extra_limit_field": true
        },
        {
          "kind": "weekly_all",
          "group": "weekly",
          "percent": 10,
          "multiplier": "1.5x"
        }
      ]
    }"#;
    let summary = summary_from_usage(serde_json::from_str(json).expect("parses with extra fields"));
    assert_eq!(summary.groups[0].buckets[0].multiplier.as_deref(), Some("2x"));
    assert_eq!(summary.groups[0].buckets[1].multiplier.as_deref(), Some("1.5x"));
    assert_eq!(summary.notes.len(), 1);
    assert_eq!(summary.notes[0].label, "Extra usage enabled");
    assert_eq!(summary.notes[0].detail.as_deref(), Some("42% used"));
    assert_eq!(summary.notes[0].expires_at.as_deref(), Some("2026-12-01T00:00:00+00:00"));

    // Snapshot preserves notes and multiplier
    let snap = QuotaSnapshot::from_summary(summary, utc(12, 0, 0), false);
    assert_eq!(snap.notes.len(), 1);
    assert_eq!(bucket(&snap, "session").multiplier.as_deref(), Some("2x"));
}

#[test]
fn disabled_extra_usage_and_unit_multiplier_are_omitted() {
    let json = r#"{
      "extra_usage": {"is_enabled": false, "utilization": 0},
      "limits": [
        {"kind": "session", "group": "session", "percent": 25, "multiplier": 1}
      ]
    }"#;
    let summary = summary_from_usage(serde_json::from_str(json).unwrap());
    assert!(summary.notes.is_empty());
    assert!(summary.groups[0].buckets[0].multiplier.is_none());
}

#[test]
fn resolve_credentials_valid_cli_login_ignores_long_lived_flag() {
    let now = utc(12, 0, 0);
    let future = now.timestamp_millis() + 60_000;
    let ok = format!(r#"{{"claudeAiOauth":{{"accessToken":"fake-cli-tok","expiresAt":{future}}}}}"#);
    assert_eq!(resolve_credentials_token(Some(&ok), false, now).unwrap(), "fake-cli-tok");
    assert_eq!(resolve_credentials_token(Some(&ok), true, now).unwrap(), "fake-cli-tok");
}

#[test]
fn resolve_credentials_unusable_with_long_lived_token_returns_neutral_message() {
    let now = utc(12, 0, 0);
    let expired = r#"{"claudeAiOauth":{"accessToken":"fake-old","expiresAt":0}}"#;
    let empty = r#"{"claudeAiOauth":{"accessToken":""}}"#;
    let cases = [None, Some(expired), Some(empty), Some("{}"), Some("not json")];
    for case in cases {
        let err = resolve_credentials_token(case, true, now).unwrap_err();
        assert_eq!(err, LIVE_ONLY_MESSAGE);
        let lower = err.to_lowercase();
        assert!(!lower.contains("expired"), "{err}");
        assert!(!lower.contains("not signed in"), "{err}");
        assert!(!lower.contains("run `claude`"), "{err}");
    }
}

#[test]
fn resolve_credentials_unusable_without_long_lived_token_keeps_existing_messages() {
    let now = utc(12, 0, 0);
    let expired = r#"{"claudeAiOauth":{"accessToken":"fake-old","expiresAt":0}}"#;
    let empty = r#"{"claudeAiOauth":{"accessToken":""}}"#;
    assert_eq!(resolve_credentials_token(None, false, now).unwrap_err(), "no Claude Code credentials found");
    assert_eq!(
        resolve_credentials_token(Some(expired), false, now).unwrap_err(),
        "Claude OAuth token expired; run `claude` to refresh"
    );
    assert_eq!(resolve_credentials_token(Some(empty), false, now).unwrap_err(), "Claude OAuth token missing");
    assert_eq!(
        resolve_credentials_token(Some("{}"), false, now).unwrap_err(),
        "Claude Code is not signed in with a subscription"
    );
    assert_eq!(resolve_credentials_token(Some("not json"), false, now).unwrap_err(), "unreadable Claude credentials");
}

#[tokio::test]
async fn live_snapshot_past_ttl_with_neutral_failure_stays_stale_without_expired_error() {
    let (cache, now, calls) = cache_with(vec![Err(LIVE_ONLY_MESSAGE.into())]);
    cache.record_live_windows(&live_windows()).await;
    let fresh = cache.get().await;
    let recorded_at = fresh.fetched_at.clone();
    assert!(fresh.available && !fresh.stale);

    *now.lock().unwrap() = utc(12, 2, 0);
    let stale = cache.get().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(stale.available && stale.stale);
    assert_eq!(stale.fetched_at, recorded_at);
    assert_eq!(stale.groups.len(), 1);
    assert!((bucket(&stale, "session").remaining_fraction - 0.38).abs() < 1e-9);
    assert_eq!(stale.error.as_deref(), Some(LIVE_ONLY_MESSAGE));
    assert!(!stale.error.as_deref().unwrap_or_default().to_lowercase().contains("expired"));
}
