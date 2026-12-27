use std::time::{Duration, Instant};

use crate::policy::{
    CRASH_WINDOW, CrashTracker, NavigationDecision, classify_navigation, crash_html,
    is_same_app_origin, is_trusted_origin, offline_html, should_show_offline_page, url_origin,
};

#[test]
fn classifies_same_origin_and_external_links() {
    let app = "http://127.0.0.1:4040";
    assert_eq!(
        classify_navigation("http://127.0.0.1:4040/session/123", app, true),
        NavigationDecision::AllowInApp
    );
    assert_eq!(
        classify_navigation("http://localhost:4040/", app, true),
        NavigationDecision::AllowInApp
    );
    assert_eq!(
        classify_navigation("https://github.com/mahcodeorg/mahcode", app, true),
        NavigationDecision::OpenExternal
    );
    assert_eq!(
        classify_navigation("file:///etc/passwd", app, true),
        NavigationDecision::Deny
    );
    assert_eq!(
        classify_navigation("blob:http://127.0.0.1:4040/abc", app, false),
        NavigationDecision::AllowInApp
    );
}

#[test]
fn parses_http_origins_and_escapes_offline_html() {
    assert_eq!(
        url_origin("HTTPS://Example.COM:8443/path?x=1"),
        Some(("https".to_string(), "example.com:8443".to_string()))
    );
    let html = offline_html("http://127.0.0.1:4040", "<script>alert(1)</script>");
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
}

#[test]
fn offline_page_ignores_cancelled_data_and_non_target_uris() {
    let app = "http://127.0.0.1:4040";
    assert!(should_show_offline_page(app, app, false));
    assert!(!should_show_offline_page(app, app, true));
    assert!(!should_show_offline_page("data:text/html,hi", app, false));
    assert!(!should_show_offline_page("https://example.com/", app, false));
}

#[test]
fn trusted_origin_checks_app_origin_and_loopback() {
    let app = "https://mahcode.internal:8443";
    assert!(is_trusted_origin("https://mahcode.internal:8443/chat", app));
    assert!(is_trusted_origin("http://127.0.0.1:4040/", app));
    assert!(!is_trusted_origin("https://evil.example.com/", app));
    assert!(!is_trusted_origin("file:///etc/passwd", app));
}

#[test]
fn same_app_origin_requires_exact_scheme_and_authority() {
    let app = "http://127.0.0.1:4040";
    assert!(is_same_app_origin("http://127.0.0.1:4040/chat", app));
    assert!(!is_same_app_origin("http://127.0.0.1:5050/", app));
    assert!(!is_same_app_origin("http://localhost:4040/", app));
    assert!(!is_same_app_origin("https://127.0.0.1:4040/", app));
}

#[test]
fn crash_tracker_caps_reloads_and_recovers_after_window() {
    let mut tracker = CrashTracker::default();
    let t0 = Instant::now();
    assert!(tracker.record_and_should_reload(t0));
    assert!(tracker.record_and_should_reload(t0 + Duration::from_secs(5)));
    assert!(!tracker.record_and_should_reload(t0 + Duration::from_secs(10)));

    // After the rolling window elapses, automatic reload is allowed again.
    assert!(tracker.record_and_should_reload(t0 + CRASH_WINDOW + Duration::from_secs(11)));

    let html = crash_html("http://127.0.0.1:4040/<x>");
    assert!(html.contains("Reload"));
    assert!(!html.contains("setTimeout"));
    assert!(!html.contains("<x>"));
    assert!(html.contains("&lt;x&gt;"));
}
