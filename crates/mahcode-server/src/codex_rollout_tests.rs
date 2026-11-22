use std::fs;

use tempfile::TempDir;

use super::*;

fn tc(input: u64, window: u64) -> String {
    format!(
        r#"{{"timestamp":"2026-11-22T10:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":999999}},"last_token_usage":{{"input_tokens":{input},"output_tokens":5}},"model_context_window":{window}}},"rate_limits":null}}}}"#
    )
}

const NULL_INFO: &str = r#"{"timestamp":"t","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"primary":{"used_percent":12.0,"window_minutes":300,"resets_at":1763830000},"secondary":null}}}"#;

#[test]
fn last_token_count_wins_and_null_info_skipped() {
    let text = [tc(100, 272_000), "not json".into(), tc(5_000, 272_000), NULL_INFO.into(), "{\"type\":\"x\"}".into()].join("\n");
    assert_eq!(last_context(&text), Some(RolloutContext { context_tokens: 5_000, context_window: Some(272_000) }));
}

#[test]
fn no_token_count_yields_none() {
    assert_eq!(last_context("garbage\n{\"payload\":{\"type\":\"token_count\",\"info\":null}}"), None);
}

#[test]
fn rate_limits_found_and_null_skipped() {
    let null_rl = tc(1, 2);
    let text = format!("{NULL_INFO}\n{null_rl}");
    let (limits, ts) = last_rate_limits(&text).unwrap();
    assert_eq!(limits["primary"]["used_percent"], 12.0);
    assert_eq!(ts.as_deref(), Some("t"));
}

#[test]
fn finds_thread_rollout_by_id() {
    let dir = TempDir::new().unwrap();
    let old = dir.path().join("2026/11/01");
    let new = dir.path().join("2026/11/22");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&new).unwrap();
    fs::write(old.join("rollout-2026-11-01T00-00-00-abc-123.jsonl"), tc(1, 1)).unwrap();
    fs::write(new.join("rollout-2026-11-22T00-00-00-other.jsonl"), tc(2, 2)).unwrap();
    let found = find_rollout_in(dir.path(), "abc-123").unwrap();
    assert!(found.ends_with("rollout-2026-11-01T00-00-00-abc-123.jsonl"));
    assert_eq!(find_rollout_in(dir.path(), "missing"), None);
    assert_eq!(find_rollout_in(dir.path(), ""), None);
    assert_eq!(recent_rollouts(dir.path(), 5).len(), 2);
}

#[test]
fn read_tail_drops_partial_line() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.jsonl");
    fs::write(&path, "aaaaaaaaaa\nbbb\n").unwrap();
    assert_eq!(read_tail(&path, 6).unwrap(), "bbb\n");
    assert_eq!(read_tail(&path, 100).unwrap(), "aaaaaaaaaa\nbbb\n");
}
