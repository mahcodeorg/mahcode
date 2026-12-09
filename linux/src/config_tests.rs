use crate::config::{parse_args, resolve_default_url, validate_start_url};

#[test]
fn resolves_default_url_with_precedence() {
    assert_eq!(
        resolve_default_url(None, None, None, None),
        "http://127.0.0.1:4040"
    );

    let daemon_env = "# comment\nHOST=0.0.0.0\nPORT=4141\n";
    assert_eq!(
        resolve_default_url(None, None, None, Some(daemon_env)),
        "http://127.0.0.1:4141"
    );
    assert_eq!(
        resolve_default_url(None, Some("127.0.0.2"), Some("5050"), Some(daemon_env)),
        "http://127.0.0.2:5050"
    );
    assert_eq!(
        resolve_default_url(
            Some("https://mahcode.example.com"),
            Some("127.0.0.2"),
            Some("5050"),
            Some(daemon_env),
        ),
        "https://mahcode.example.com"
    );
}

#[test]
fn parses_cli_flags_and_rejects_invalid_urls() {
    let cfg = parse_args(
        vec![
            "--url=http://localhost:5173".to_string(),
            "--inspector".to_string(),
        ],
        "http://127.0.0.1:4040".to_string(),
        false,
    )
    .expect("valid args");
    assert_eq!(cfg.url, "http://localhost:5173");
    assert!(cfg.inspector);
    assert!(!cfg.show_help);

    let err = parse_args(
        vec!["--url".to_string(), "file:///etc/passwd".to_string()],
        "http://127.0.0.1:4040".to_string(),
        false,
    )
    .unwrap_err();
    assert!(err.contains("invalid URL"));
}

#[test]
fn validate_start_url_requires_http_or_https() {
    assert!(validate_start_url("http://127.0.0.1:4040").is_ok());
    assert!(validate_start_url("https://relay.example.com").is_ok());
    assert!(validate_start_url("javascript:alert(1)").is_err());
}
