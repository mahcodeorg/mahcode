use std::fs;

use serde_json::json;
use tempfile::TempDir;

use super::*;

#[test]
fn maps_primary_and_secondary() {
    let limits = json!({
        "primary": {"used_percent": 12.0, "window_minutes": 300, "resets_at": 1763830000},
        "secondary": {"used_percent": 40.0, "window_minutes": 10080, "resets_at": 1764200000},
        "plan_type": "pro"
    });
    let summary = summary_from_rate_limits(&limits, None).unwrap();
    let b = &summary.groups[0].buckets;
    assert_eq!(b.len(), 2);
    assert_eq!(b[0].window, "5h");
    assert!((b[0].remaining_fraction - 0.88).abs() < 1e-9);
    assert_eq!(b[0].reset_time.as_deref(), Some("2025-11-22T16:46:40Z"));
    assert_eq!(b[1].window, "weekly");
    assert_eq!(summary.description.as_deref(), Some("ChatGPT pro plan"));
}

#[test]
fn resets_in_seconds_relative_to_timestamp() {
    let limits = json!({"primary": {"used_percent": 50.0, "window_minutes": 300, "resets_in_seconds": 60}, "secondary": null});
    let summary = summary_from_rate_limits(&limits, Some("2026-11-22T10:00:00Z")).unwrap();
    let b = &summary.groups[0].buckets;
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].reset_time.as_deref(), Some("2026-11-22T10:01:00Z"));
}

#[test]
fn empty_limits_are_none() {
    assert!(summary_from_rate_limits(&json!({"primary": null}), None).is_none());
    assert_eq!(window_label(None, "weekly"), "weekly");
    assert_eq!(window_label(Some(120), "x"), "2h");
}

#[test]
fn unavailable_without_files() {
    let dir = TempDir::new().unwrap();
    assert!(!snapshot_from(Some(dir.path()), Utc::now()).available);
    assert!(!snapshot_from(None, Utc::now()).available);
}

#[test]
fn scan_reads_newest_rollout() {
    let dir = TempDir::new().unwrap();
    let day = dir.path().join("2026/11/22");
    fs::create_dir_all(&day).unwrap();
    let line = r#"{"timestamp":"2026-11-22T10:00:00Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"primary":{"used_percent":25.0,"window_minutes":300,"resets_at":1763830000}}}}"#;
    fs::write(day.join("rollout-x-t1.jsonl"), format!("bad line\n{line}\n")).unwrap();
    let snap = snapshot_from(Some(dir.path()), Utc::now());
    assert!(snap.available);
    assert!((snap.groups[0].buckets[0].remaining_fraction - 0.75).abs() < 1e-9);
}

#[tokio::test]
async fn get_with_plan_force_refetches_inside_ttl() {
    let dir = TempDir::new().unwrap();
    let day = dir.path().join("2026/11/22");
    fs::create_dir_all(&day).unwrap();
    let file = day.join("rollout-x-t1.jsonl");
    let line1 = r#"{"timestamp":"2026-11-22T10:00:00Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"plan_type":"plus","primary":{"used_percent":20.0,"window_minutes":300,"resets_at":1763830000}}}}"#;
    fs::write(&file, format!("{line1}\n")).unwrap();

    let cache = CodexQuotaCache::with_sessions(Some(dir.path().to_path_buf()));
    let (snap1, plan1) = cache.get_with_plan_force(false).await;
    assert_eq!(plan1.as_deref(), Some("plus"));
    assert!((snap1.groups[0].buckets[0].remaining_fraction - 0.80).abs() < 1e-9);

    let line2 = r#"{"timestamp":"2026-11-22T10:05:00Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"plan_type":"pro","primary":{"used_percent":60.0,"window_minutes":300,"resets_at":1763830000}}}}"#;
    fs::write(&file, format!("{line1}\n{line2}\n")).unwrap();

    // Within TTL and force=false -> serves cached 0.80 / plus.
    let (cached, cached_plan) = cache.get_with_plan_force(false).await;
    assert_eq!(cached_plan.as_deref(), Some("plus"));
    assert!((cached.groups[0].buckets[0].remaining_fraction - 0.80).abs() < 1e-9);

    // Within TTL and force=true -> rescans and returns 0.40 / pro.
    let (forced, forced_plan) = cache.get_with_plan_force(true).await;
    assert_eq!(forced_plan.as_deref(), Some("pro"));
    assert!((forced.groups[0].buckets[0].remaining_fraction - 0.40).abs() < 1e-9);
}
