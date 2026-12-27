use super::*;

use chrono::{TimeZone, Utc};
use std::time::Duration;

// ---------------------------------------------------------------------------
// A controllable clock for cache TTL tests
// ---------------------------------------------------------------------------

struct FakeClock(DateTime<Utc>);

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s).single().expect("valid time")
}

// ---------------------------------------------------------------------------
// flag_value
// ---------------------------------------------------------------------------

#[test]
fn flag_value_extracts_space_separated_flag() {
    let line = "97940 /Applications/Antigravity.app/.../language_server --standalone --https_server_port 0 --csrf_token 0f6ef12f-9b34-4693-a1e4-34d5597971fe --other x";
    assert_eq!(
        flag_value(line, "--https_server_port"),
        Some("0".to_string())
    );
    assert_eq!(
        flag_value(line, "--csrf_token"),
        Some("0f6ef12f-9b34-4693-a1e4-34d5597971fe".to_string())
    );
    assert_eq!(flag_value(line, "--other"), Some("x".to_string()));
    assert_eq!(flag_value(line, "--missing"), None);
}

#[test]
fn flag_value_extracts_equals_form() {
    let line = "97940 language_server --https_server_port=0 --csrf_token=abc-123";
    assert_eq!(flag_value(line, "--https_server_port"), Some("0".to_string()));
    assert_eq!(flag_value(line, "--csrf_token"), Some("abc-123".to_string()));
}

// ---------------------------------------------------------------------------
// parse_language_server_line
// ---------------------------------------------------------------------------

#[test]
fn parse_language_server_line_parses_port_zero_and_csrf() {
    let line = "  97940   /Applications/Antigravity.app/Contents/Resources/bin/language_server --standalone --https_server_port 0 --csrf_token 0f6ef12f-9b34-4693-a1e4-34d5597971fe --host_bridge_url=http://127.0.0.1:59553";
    let (pid, port, csrf) = parse_language_server_line(line).expect("parsed");
    assert_eq!(pid, 97940);
    assert_eq!(port, 0);
    assert_eq!(csrf, "0f6ef12f-9b34-4693-a1e4-34d5597971fe");
}

#[test]
fn parse_language_server_line_ignores_non_lang_processes() {
    let line = "1234 /usr/bin/sleep 100";
    assert!(parse_language_server_line(line).is_none());
}

#[test]
fn parse_language_server_line_requires_csrf_and_port() {
    let line = "9999 language_server --https_server_port 0"; // no csrf
    assert!(parse_language_server_line(line).is_none());

    let line = "9999 language_server --csrf_token abc"; // no port
    assert!(parse_language_server_line(line).is_none());
}

// ---------------------------------------------------------------------------
// resolve_real_port fallback behavior (unit-level, no network)
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[tokio::test]
async fn resolve_real_port_with_impossible_pid_returns_none() {
    assert!(resolve_real_port(0).await.is_none());
}

// ---------------------------------------------------------------------------
// parse_lsof_listen_ports
// ---------------------------------------------------------------------------

#[test]
fn parse_lsof_listen_ports_returns_first_loopback_port() {
    let output = "\
p97940
f7
PTCP
n127.0.0.1:59555
f8
PTCP
n127.0.0.1:59556
f9
PTCP
n127.0.0.1:59581
";
    assert_eq!(parse_lsof_listen_ports(output, 97940), Some(59555));
}

#[test]
fn parse_lsof_listen_ports_skips_other_pids_and_non_socket_lines() {
    let output = "\
p11111
f5
PTCP
n127.0.0.1:44444
p97940
fcwd
n/
ftxt
n/Applications/Antigravity.app/Contents/Resources/bin/language_server
f0
n->(none)
f3
ncount=0, state=0xa
f7
PTCP
n127.0.0.1:59555
";
    assert_eq!(parse_lsof_listen_ports(output, 97940), Some(59555));
}

#[test]
fn parse_lsof_listen_ports_prefers_ipv4_loopback_over_wildcard() {
    let output = "\
p97940
f6
PTCP
n*:50553
f7
PTCP
n127.0.0.1:59555
";
    assert_eq!(parse_lsof_listen_ports(output, 97940), Some(59555));
}

#[test]
fn parse_lsof_listen_ports_treats_ipv6_loopback_as_loopback() {
    let output = "\
p97940
f6
PTCP
n*:50553
f7
PTCP
n[::1]:6985
";
    assert_eq!(parse_lsof_listen_ports(output, 97940), Some(6985));
}

#[test]
fn parse_lsof_listen_ports_falls_back_to_wildcard_when_no_loopback() {
    let output = "\
p97940
f6
PTCP
n*:50553
";
    assert_eq!(parse_lsof_listen_ports(output, 97940), Some(50553));
}

// ---------------------------------------------------------------------------
// JSON deserialization of real response shape
// ---------------------------------------------------------------------------

#[test]
fn deserialize_real_quota_summary() {
    let json = r#"
    {
      "response": {
        "groups": [
          {
            "displayName": "Gemini Models",
            "description": "Models within this group: Gemini 4 Hydrogen, Gemini 3.8 Flash",
            "buckets": [
              {
                "bucketId": "gemini-weekly",
                "displayName": "Weekly Limit Remaining",
                "description": "You have used some of your weekly limit, it will fully refresh in 5 days, 17 hours.",
                "window": "weekly",
                "remainingFraction": 0.62386996,
                "resetTime": "2026-11-21T14:45:20Z"
              },
              {
                "bucketId": "gemini-5h",
                "displayName": "Five Hour Limit Remaining",
                "description": "You have used some of your 5-hour limit, it will fully refresh in 1 hour, 38 minutes.",
                "window": "5h",
                "remainingFraction": 0.19619854,
                "resetTime": "2026-11-15T22:47:13Z"
              }
            ]
          },
          {
            "displayName": "Claude and GPT models",
            "buckets": [
              {
                "bucketId": "3p-weekly",
                "displayName": "Weekly Limit Remaining",
                "window": "weekly",
                "remainingFraction": 0.9804416,
                "resetTime": "2026-11-22T18:00:25Z"
              },
              {
                "bucketId": "3p-5h",
                "displayName": "Five Hour Limit Remaining",
                "window": "5h",
                "remainingFraction": 0.9608832,
                "resetTime": "2026-11-15T23:00:25Z"
              }
            ]
          },
          {
            "displayName": "Gemini 4 Argon",
            "buckets": [
              {
                "bucketId": "gemini-argon-wtu-weekly",
                "displayName": "Gemini 4 Argon Weekly Limit",
                "window": "weekly",
                "remainingFraction": 1,
                "resetTime": "2026-11-22T21:09:06Z"
              }
            ]
          }
        ],
        "description": "Within each group, models share a weekly limit..."
      }
    }
    "#;

    let envelope: QuotaSummaryEnvelope = serde_json::from_str(json).expect("deserializes");
    let summary = envelope.response;
    assert_eq!(summary.groups.len(), 3);

    let gemini = &summary.groups[0];
    assert_eq!(gemini.display_name, "Gemini Models");
    assert_eq!(
        gemini.description.as_deref(),
        Some("Models within this group: Gemini 4 Hydrogen, Gemini 3.8 Flash")
    );
    assert_eq!(gemini.buckets.len(), 2);
    assert_eq!(gemini.buckets[0].bucket_id, "gemini-weekly");
    assert_eq!(gemini.buckets[0].window, "weekly");
    assert!((gemini.buckets[0].remaining_fraction - 0.62386996).abs() < f64::EPSILON);
    assert_eq!(
        gemini.buckets[0].reset_time.as_deref(),
        Some("2026-11-21T14:45:20Z")
    );

    let argon = &summary.groups[2];
    assert_eq!(argon.display_name, "Gemini 4 Argon");
    assert_eq!(argon.description, None);
    assert_eq!(argon.buckets.len(), 1);
    assert_eq!(argon.buckets[0].remaining_fraction, 1.0);

    assert_eq!(
        summary.description.as_deref(),
        Some("Within each group, models share a weekly limit...")
    );
}

#[test]
fn deserialize_tolerates_missing_fields() {
    let json = r#"
    {
      "response": {
        "groups": [
          {
            "displayName": "Only Group",
            "buckets": [
              {
                "bucketId": "b1",
                "displayName": "Bucket One",
                "window": "daily",
                "remainingFraction": 0.5
              }
            ]
          }
        ]
      }
    }
    "#;
    let envelope: QuotaSummaryEnvelope = serde_json::from_str(json).expect("deserializes");
    let summary = envelope.response;
    assert_eq!(summary.description, None);
    let g = &summary.groups[0];
    assert_eq!(g.description, None);
    let b = &g.buckets[0];
    assert_eq!(b.description, None);
    assert_eq!(b.reset_time, None);
    assert!((b.remaining_fraction - 0.5).abs() < f64::EPSILON);
}

// ---------------------------------------------------------------------------
// Cache TTL / stale logic
// ---------------------------------------------------------------------------

struct OfflineSource;

impl QuotaSource for OfflineSource {
    fn discover(&self) -> BoxFuture<'_, Option<DiscoveredServer>> {
        Box::pin(async { None })
    }

    fn fetch<'a>(
        &'a self,
        _port: u16,
        _csrf: &'a str,
    ) -> BoxFuture<'a, Result<QuotaSummary, QuotaError>> {
        Box::pin(async { Err(QuotaError::Client("offline test".into())) })
    }
}

fn make_cache_at(now: DateTime<Utc>) -> AntigravityQuotaCache {
    AntigravityQuotaCache::with_clock_and_source(FakeClock(now), OfflineSource)
}

#[tokio::test]
async fn cache_returns_error_without_server() {
    let base = utc(2026, 11, 15, 12, 0, 0);
    let cache = make_cache_at(base);

    // No language_server process available offline -> not available, no stale data.
    let snapshot = cache.get().await;
    assert!(!snapshot.available);
    assert!(snapshot.error.is_some());
    assert!(!snapshot.stale);
}

#[tokio::test]
async fn cache_rate_limits_failed_discovery() {
    let base = utc(2026, 11, 15, 12, 0, 0);
    let cache = make_cache_at(base);

    // First call: no server -> error, records attempt time.
    let _ = cache.get().await;

    // Second call immediately after: rate-limited, returns the same error without
    // a fresh discovery attempt.
    let snapshot = cache.get().await;
    assert!(!snapshot.available);
    assert!(snapshot.error.is_some());
    assert!(!snapshot.stale);
}

#[tokio::test]
async fn cache_allows_retry_after_failed_discovery_window() {
    let base = utc(2026, 11, 15, 12, 0, 0);
    let cache = make_cache_at(base);

    let _ = cache.get().await; // records attempt at base
    // A fresh cache at a later time (past the 30s window) again attempts discovery
    // and fails offline (no server), returning an error.
    let cache2 = make_cache_at(base + Duration::from_secs(31));
    let snapshot = cache2.get().await;
    assert!(!snapshot.available);
    assert!(snapshot.error.is_some());
}

#[test]
fn snapshot_mapping() {
    let summary = QuotaSummary {
        groups: vec![QuotaGroup {
            display_name: "Gemini Models".into(),
            description: Some("desc".into()),
            buckets: vec![QuotaBucket {
                bucket_id: "gemini-weekly".into(),
                display_name: "Weekly Limit Remaining".into(),
                description: Some("You have used some...".into()),
                window: "weekly".into(),
                remaining_fraction: 0.62,
                reset_time: Some("2026-11-21T14:45:20Z".into()),
                multiplier: None,
            }],
        }],
        description: Some("Within each group...".into()),
        notes: Vec::new(),
    };
    let fetched_at = utc(2026, 11, 15, 12, 0, 0);
    let snapshot = QuotaSnapshot::from_summary(summary.clone(), fetched_at, false);
    assert!(snapshot.available);
    assert_eq!(snapshot.groups.len(), 1);
    assert_eq!(snapshot.groups[0].buckets[0].bucket_id, "gemini-weekly");
    assert_eq!(snapshot.fetched_at, Some("2026-11-15T12:00:00Z".to_string()));
    assert!(!snapshot.stale);
    assert!(snapshot.error.is_none());

    let stale = QuotaSnapshot::from_summary(summary, fetched_at, true);
    assert!(stale.stale);
    assert!(stale.available);

    let empty = QuotaSnapshot::unavailable();
    assert!(!empty.available);
    assert!(empty.groups.is_empty());
    assert!(empty.fetched_at.is_none());
    assert!(!empty.stale);
    assert!(empty.error.is_none());

    let err = QuotaSnapshot::unavailable_with_error("no server".into());
    assert!(!err.available);
    assert_eq!(err.error.as_deref(), Some("no server"));
}

#[test]
fn to_rfc3339_utc_renders_z_suffix() {
    let dt = utc(2026, 11, 15, 12, 0, 0);
    assert_eq!(super::to_rfc3339_utc(dt), "2026-11-15T12:00:00Z");
}

// ---------------------------------------------------------------------------
// Daemon discovery files (~/.gemini/antigravity/daemon/*.json)
// ---------------------------------------------------------------------------

#[test]
fn parse_daemon_discovery_extracts_valid_payload() {
    let raw = r#"{"pid":10227,"httpsPort":60981,"httpPort":60982,"lsVersion":"2.34.0","csrfToken":"tok-123"}"#;
    assert_eq!(
        parse_daemon_discovery(raw),
        Some((10227, 60981, "tok-123".to_string()))
    );
}

#[test]
fn parse_daemon_discovery_rejects_invalid_or_incomplete_payloads() {
    assert_eq!(parse_daemon_discovery("not json"), None);
    assert_eq!(
        parse_daemon_discovery(r#"{"pid":0,"httpsPort":60981,"csrfToken":"tok"}"#),
        None
    );
    assert_eq!(
        parse_daemon_discovery(r#"{"pid":10,"httpsPort":0,"csrfToken":"tok"}"#),
        None
    );
    assert_eq!(
        parse_daemon_discovery(r#"{"pid":10,"httpsPort":60981,"csrfToken":"  "}"#),
        None
    );
}

#[tokio::test]
async fn discover_from_daemon_dir_skips_stale_and_picks_live_pid() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("notes.txt"),
        r#"{"pid":999,"httpsPort":11111,"csrfToken":"ignored"}"#,
    )
    .expect("write non-json");
    std::fs::write(
        dir.path().join("hub_11111.json"),
        r#"{"pid":111,"httpsPort":11111,"csrfToken":"stale-token"}"#,
    )
    .expect("write stale");
    std::fs::write(
        dir.path().join("hub_22222.json"),
        r#"{"pid":222,"httpsPort":22222,"csrfToken":"live-token"}"#,
    )
    .expect("write live");

    let found = discover_from_daemon_dir(dir.path(), |pid| async move { pid == 222 }).await;
    assert_eq!(found, Some((22222, "live-token".to_string())));

    let none_alive = discover_from_daemon_dir(dir.path(), |_| async { false }).await;
    assert_eq!(none_alive, None);
}

#[tokio::test]
async fn get_with_force_refetches_inside_ttl() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingSource(AtomicUsize);

    impl QuotaSource for CountingSource {
        fn discover(&self) -> BoxFuture<'_, Option<DiscoveredServer>> {
            Box::pin(async { Some((12345, "csrf".to_string())) })
        }

        fn fetch<'a>(
            &'a self,
            _port: u16,
            _csrf: &'a str,
        ) -> BoxFuture<'a, Result<QuotaSummary, QuotaError>> {
            Box::pin(async {
                let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(QuotaSummary {
                    groups: vec![QuotaGroup {
                        display_name: format!("fetch-{n}"),
                        description: None,
                        buckets: Vec::new(),
                    }],
                    description: None,
                    notes: Vec::new(),
                })
            })
        }
    }

    let base = utc(2026, 11, 15, 12, 0, 0);
    let cache = AntigravityQuotaCache::with_clock_and_source(
        FakeClock(base),
        CountingSource(AtomicUsize::new(0)),
    );

    let first = cache.get_with_force(false).await;
    assert_eq!(first.groups[0].display_name, "fetch-1");

    // Within TTL and force=false -> serves cached fetch-1.
    let cached = cache.get_with_force(false).await;
    assert_eq!(cached.groups[0].display_name, "fetch-1");

    // Within TTL and force=true -> refetches fetch-2.
    let forced = cache.get_with_force(true).await;
    assert_eq!(forced.groups[0].display_name, "fetch-2");
}
