use super::proxy_http::{filter_headers, timeout_for, valid_path};
use super::register::normalize_relay_url;
use super::state::{RelayFiles, RelayStateFile};
use super::tunnel::{Backoff, ws_url};

#[test]
fn relay_url_requires_https_except_localhost() {
    assert_eq!(
        normalize_relay_url("https://relay.example/").unwrap(),
        "https://relay.example"
    );
    assert!(normalize_relay_url("http://relay.example").is_err());
    assert!(normalize_relay_url("http://127.0.0.1:9000").is_ok());
    assert!(normalize_relay_url("https://u@relay.example").is_err());
}

#[test]
fn ws_url_maps_scheme() {
    assert_eq!(
        ws_url("https://r.example", "/v1/tunnel"),
        "wss://r.example/v1/tunnel"
    );
    assert_eq!(ws_url("http://127.0.0.1:1", "/x"), "ws://127.0.0.1:1/x");
}

#[test]
fn path_rules() {
    assert!(valid_path("/api/v1/sessions?limit=5"));
    assert!(valid_path("/api/ws"));
    for bad in [
        "/v1/x",
        "/api//x",
        "/api/../x",
        "/api/%2e%2e/x",
        "/api/x#y",
        "/api/a\\b",
        "/api/%2F",
        "/api/x/",
    ] {
        assert!(!valid_path(bad), "{bad}");
    }
}

#[test]
fn header_allow_list() {
    let headers = vec![
        ("Accept".to_string(), "a".to_string()),
        ("Authorization".to_string(), "b".to_string()),
        ("X-Mahcode-Relay-Device".to_string(), "c".to_string()),
    ];
    assert_eq!(
        filter_headers(&headers, &["accept"]),
        vec![("accept".to_string(), "a".to_string())]
    );
}

#[test]
fn wait_paths_get_long_timeout() {
    assert_eq!(timeout_for("/api/v1/sessions/x/wait?t=1").as_secs(), 600);
    assert_eq!(timeout_for("/api/v1/sessions").as_secs(), 120);
    assert_eq!(timeout_for("/api/bots/b1/compact").as_secs(), 1200);
    assert_eq!(timeout_for("/api/workspaces/w/git/pr").as_secs(), 1200);
}

#[test]
fn backoff_grows_and_caps() {
    let mut backoff = Backoff::new();
    let first = backoff.next_delay();
    assert!(first.as_millis() >= 500 && first.as_millis() <= 1000);
    for _ in 0..10 {
        backoff.next_delay();
    }
    assert!(backoff.next_delay().as_secs() <= 60);
}

#[test]
fn state_files_round_trip_with_private_modes() {
    let dir = tempfile::tempdir().unwrap();
    let files = RelayFiles::new(dir.path().join("relay"));
    let key = files.load_or_create_static_key().unwrap();
    assert_eq!(files.load_or_create_static_key().unwrap(), key);
    files.save_machine_secret("s3cret").unwrap();
    assert_eq!(files.machine_secret().as_deref(), Some("s3cret"));
    let state = RelayStateFile {
        relay_url: "https://r".into(),
        machine_id: "m".into(),
        machine_name: "Mac".into(),
        enabled: true,
    };
    files.save_state(&state).unwrap();
    assert_eq!(files.state(), Some(state));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(files.dir().join("static_key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let dir_mode = std::fs::metadata(files.dir()).unwrap().permissions().mode();
        assert_eq!(dir_mode & 0o777, 0o700);
    }
    files.remove_all().unwrap();
    assert!(files.state().is_none());
}
