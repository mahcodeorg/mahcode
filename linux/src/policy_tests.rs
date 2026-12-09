use crate::policy::{NavigationDecision, classify_navigation, offline_html, url_origin};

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
