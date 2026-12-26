use axum::http::HeaderMap;

use crate::db::Database;
use crate::routes_host::{current_platform, ensure_host_id, is_loopback_request, read_hostname};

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

#[test]
fn read_hostname_falls_back_to_computername() {
    let orig_host = std::env::var_os("HOSTNAME");
    let orig_comp = std::env::var_os("COMPUTERNAME");
    // SAFETY: unit test runs isolated env mutation and restores original values.
    unsafe {
        std::env::remove_var("HOSTNAME");
        std::env::set_var("COMPUTERNAME", "WIN-TEST-BOX");
    }
    let got = read_hostname();
    unsafe {
        match orig_host {
            Some(v) => std::env::set_var("HOSTNAME", v),
            None => std::env::remove_var("HOSTNAME"),
        }
        match orig_comp {
            Some(v) => std::env::set_var("COMPUTERNAME", v),
            None => std::env::remove_var("COMPUTERNAME"),
        }
    }
    assert_eq!(got, "WIN-TEST-BOX");
}
