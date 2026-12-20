use axum::http::HeaderMap;

use crate::db::Database;
use crate::routes_host::{current_platform, ensure_host_id, is_loopback_request};

#[test]
fn ensure_host_id_is_stable_across_calls() {
    let db = Database::open_in_memory().expect("db");
    let first = ensure_host_id(&db).expect("first");
    let second = ensure_host_id(&db).expect("second");
    assert!(!first.is_empty());
    assert_eq!(first, second);
}

#[test]
fn current_platform_is_known_value() {
    assert!(["linux", "macos", "windows"].contains(&current_platform()));
}

#[test]
fn loopback_detection_checks_peer_and_host_fallback() {
    let mut headers = HeaderMap::new();
    headers.insert("host", "localhost:3000".parse().expect("header"));
    assert!(is_loopback_request(None, &headers));

    headers.insert("host", "remote.example.com".parse().expect("header"));
    assert!(!is_loopback_request(None, &headers));
}
