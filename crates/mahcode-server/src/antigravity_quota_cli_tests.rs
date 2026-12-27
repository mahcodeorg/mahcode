use super::*;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeZone, Utc};

use crate::antigravity_quota::{
    AntigravityQuotaCache, BoxFuture, Clock, DiscoveredServer, QuotaSource,
};

const SAMPLE_AGY_USAGE_JSON: &str = r#"{
  "conversation_id": "",
  "status": "SUCCESS",
  "response": "Gemini Models\tWeekly Limit Remaining\t73%\t2026-12-14T21:58:50Z\n",
  "command": {
    "name": "usage",
    "data": {
      "description": "Within each group, models share a weekly limit and a 5-hour limit.",
      "groups": [
        {
          "name": "Gemini Models",
          "description": "Models within this group: Gemini 4 Neon, Gemini 4 Hydrogen",
          "buckets": [
            {
              "id": "gemini-weekly",
              "name": "Weekly Limit Remaining",
              "description": "Fully refreshes in 5 days.",
              "window": "weekly",
              "remaining_fraction": 0.7254834175109863,
              "reset_time": "2026-12-14T21:58:50Z"
            },
            {
              "id": "gemini-5h",
              "name": "Five Hour Limit Remaining",
              "window": "5h",
              "remaining_fraction": 0.7383498549461365,
              "reset_time": "2026-12-09T15:45:10Z"
            }
          ]
        },
        {
          "name": "Claude and GPT models",
          "buckets": [
            {
              "id": "3p-weekly",
              "name": "Weekly Limit Remaining",
              "window": "weekly",
              "remaining_fraction": 1
            }
          ]
        }
      ]
    }
  }
}"#;

#[test]
fn parse_agy_usage_json_extracts_groups_and_buckets() {
    let summary = parse_agy_usage_json(SAMPLE_AGY_USAGE_JSON).expect("valid JSON parses");
    assert_eq!(
        summary.description.as_deref(),
        Some("Within each group, models share a weekly limit and a 5-hour limit.")
    );
    assert_eq!(summary.groups.len(), 2);

    let gemini = &summary.groups[0];
    assert_eq!(gemini.display_name, "Gemini Models");
    assert_eq!(
        gemini.description.as_deref(),
        Some("Models within this group: Gemini 4 Neon, Gemini 4 Hydrogen")
    );
    assert_eq!(gemini.buckets.len(), 2);
    assert_eq!(gemini.buckets[0].bucket_id, "gemini-weekly");
    assert_eq!(gemini.buckets[0].display_name, "Weekly Limit Remaining");
    assert_eq!(gemini.buckets[0].window, "weekly");
    assert!((gemini.buckets[0].remaining_fraction - 0.7254834175109863).abs() < 1e-12);
    assert_eq!(
        gemini.buckets[0].reset_time.as_deref(),
        Some("2026-12-14T21:58:50Z")
    );

    let third_party = &summary.groups[1];
    assert_eq!(third_party.display_name, "Claude and GPT models");
    assert_eq!(third_party.buckets[0].bucket_id, "3p-weekly");
    assert_eq!(third_party.buckets[0].remaining_fraction, 1.0);
    assert!(third_party.buckets[0].reset_time.is_none());
}

#[test]
fn parse_agy_usage_json_skips_leading_spinner_prefix() {
    let with_prefix = format!("\rFetching usage...\n{SAMPLE_AGY_USAGE_JSON}");
    let summary = parse_agy_usage_json(&with_prefix).expect("parses past spinner prefix");
    assert_eq!(summary.groups.len(), 2);
}

#[test]
fn parse_agy_usage_json_rejects_error_status_and_missing_data() {
    let err_payload = r#"{"status":"ERROR","response":"not logged in"}"#;
    let err = parse_agy_usage_json(err_payload).expect_err("error status fails");
    assert!(err.to_string().contains("not logged in"));

    let missing_data = r#"{"status":"SUCCESS","command":{"name":"usage"}}"#;
    assert!(parse_agy_usage_json(missing_data).is_err());

    assert!(parse_agy_usage_json("no json here").is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn fetch_cli_quota_summary_from_executes_binary_and_parses_json() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake_agy = dir.path().join("agy");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"usage\" ] && [ \"$2\" = \"--json\" ]; then\n  cat <<'EOF'\n{SAMPLE_AGY_USAGE_JSON}\nEOF\n  exit 0\nfi\necho \"unexpected args: $*\" >&2\nexit 2\n"
    );
    std::fs::write(&fake_agy, script).expect("write fake agy");
    std::fs::set_permissions(&fake_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let summary = fetch_cli_quota_summary_from(&fake_agy)
        .await
        .expect("fake agy usage succeeds");
    assert_eq!(summary.groups.len(), 2);
    assert_eq!(summary.groups[0].display_name, "Gemini Models");
}

#[cfg(unix)]
#[tokio::test]
async fn fetch_cli_quota_summary_from_reports_nonzero_exit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake_agy = dir.path().join("agy");
    std::fs::write(
        &fake_agy,
        "#!/bin/sh\nif [ \"$1\" = \"login\" ] && [ \"$2\" = \"--status\" ]; then\n  exit 0\nfi\necho 'auth required' >&2\nexit 1\n",
    )
    .expect("write");
    std::fs::set_permissions(&fake_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    crate::antigravity_discovery::clear_antigravity_auth_cache();

    let err = fetch_cli_quota_summary_from(&fake_agy)
        .await
        .expect_err("nonzero exit fails");
    assert!(err.to_string().contains("auth required"), "got: {err}");
}

struct SharedClock(Arc<Mutex<DateTime<Utc>>>);

impl Clock for SharedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

struct ScriptedQuotaSource {
    server: Option<DiscoveredServer>,
    server_result: Mutex<Option<Result<QuotaSummary, QuotaError>>>,
    cli_result: Mutex<Option<Result<QuotaSummary, QuotaError>>>,
    cli_calls: AtomicUsize,
}

impl QuotaSource for ScriptedQuotaSource {
    fn discover(&self) -> BoxFuture<'_, Option<DiscoveredServer>> {
        let server = self.server.clone();
        Box::pin(async move { server })
    }

    fn fetch<'a>(
        &'a self,
        _port: u16,
        _csrf: &'a str,
    ) -> BoxFuture<'a, Result<QuotaSummary, QuotaError>> {
        let res = self
            .server_result
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| Err(QuotaError::Client("no scripted server result".into())));
        Box::pin(async move { res })
    }

    fn fetch_cli(&self) -> BoxFuture<'_, Result<QuotaSummary, QuotaError>> {
        self.cli_calls.fetch_add(1, Ordering::SeqCst);
        let res = self
            .cli_result
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| Err(QuotaError::Client("no scripted cli result".into())));
        Box::pin(async move { res })
    }
}

fn sample_summary(group_name: &str) -> QuotaSummary {
    QuotaSummary {
        groups: vec![QuotaGroup {
            display_name: group_name.to_string(),
            description: None,
            buckets: vec![QuotaBucket {
                bucket_id: "gemini-5h".to_string(),
                display_name: "Five Hour Limit Remaining".to_string(),
                description: None,
                window: "5h".to_string(),
                remaining_fraction: 0.75,
                reset_time: None,
                multiplier: None,
            }],
        }],
        description: None,
        notes: Vec::new(),
    }
}

#[tokio::test]
async fn cache_prefers_language_server_when_available() {
    let clock = SharedClock(Arc::new(Mutex::new(
        Utc.with_ymd_and_hms(2026, 12, 9, 15, 0, 0).unwrap(),
    )));
    let source = Arc::new(ScriptedQuotaSource {
        server: Some((12345, "csrf".into())),
        server_result: Mutex::new(Some(Ok(sample_summary("From Language Server")))),
        cli_result: Mutex::new(Some(Ok(sample_summary("From CLI")))),
        cli_calls: AtomicUsize::new(0),
    });

    // Wrap via helper closure using a thin Arc delegate so we can inspect cli_calls.
    struct ArcSource(Arc<ScriptedQuotaSource>);
    impl QuotaSource for ArcSource {
        fn discover(&self) -> BoxFuture<'_, Option<DiscoveredServer>> {
            self.0.discover()
        }
        fn fetch<'a>(
            &'a self,
            port: u16,
            csrf: &'a str,
        ) -> BoxFuture<'a, Result<QuotaSummary, QuotaError>> {
            self.0.fetch(port, csrf)
        }
        fn fetch_cli(&self) -> BoxFuture<'_, Result<QuotaSummary, QuotaError>> {
            self.0.fetch_cli()
        }
    }

    let cache = AntigravityQuotaCache::with_clock_and_source(clock, ArcSource(source.clone()));
    let snap = cache.get().await;
    assert!(snap.available);
    assert!(!snap.stale);
    assert_eq!(snap.groups[0].display_name, "From Language Server");
    assert_eq!(source.cli_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn cache_falls_back_to_cli_without_language_server() {
    let clock = SharedClock(Arc::new(Mutex::new(
        Utc.with_ymd_and_hms(2026, 12, 9, 15, 0, 0).unwrap(),
    )));
    let source = ScriptedQuotaSource {
        server: None,
        server_result: Mutex::new(None),
        cli_result: Mutex::new(Some(Ok(sample_summary("From CLI")))),
        cli_calls: AtomicUsize::new(0),
    };
    let cache = AntigravityQuotaCache::with_clock_and_source(clock, source);
    let snap = cache.get().await;
    assert!(snap.available);
    assert!(!snap.stale);
    assert_eq!(snap.groups[0].display_name, "From CLI");
}

#[tokio::test]
async fn cache_falls_back_to_cli_on_language_server_error_and_serves_stale_when_both_fail() {
    let now = Arc::new(Mutex::new(
        Utc.with_ymd_and_hms(2026, 12, 9, 15, 0, 0).unwrap(),
    ));
    let source = ScriptedQuotaSource {
        server: Some((12345, "csrf".into())),
        server_result: Mutex::new(Some(Err(QuotaError::Client("server down".into())))),
        cli_result: Mutex::new(Some(Ok(sample_summary("From CLI")))),
        cli_calls: AtomicUsize::new(0),
    };
    let cache = AntigravityQuotaCache::with_clock_and_source(SharedClock(now.clone()), source);

    let fresh = cache.get().await;
    assert!(fresh.available && !fresh.stale);
    assert_eq!(fresh.groups[0].display_name, "From CLI");

    // Advance past 60s TTL; both server and CLI fail (no scripted results left) -> stale fallback.
    *now.lock().unwrap() = Utc.with_ymd_and_hms(2026, 12, 9, 15, 2, 0).unwrap();
    let stale = cache.get().await;
    assert!(stale.available && stale.stale);
    assert_eq!(stale.groups[0].display_name, "From CLI");
}
