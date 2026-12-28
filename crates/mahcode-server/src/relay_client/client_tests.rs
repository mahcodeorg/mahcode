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

#[tokio::test]
async fn revocation_during_handshake_closes_stream_with_4403() {
    use super::RelayHandle;
    use super::session::{StreamCtx, check_revocation_after_register};
    use super::tunnel::Link;
    use crate::db::{Database, RelayDeviceRecord};
    use crate::relay_proto::frame::{Frame, FrameType};

    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("test.db")).unwrap();
    let key = [7_u8; 32];
    db.insert_relay_device(&RelayDeviceRecord {
        id: "dev1".into(),
        name: "Phone".into(),
        platform: "ios".into(),
        public_key: key.to_vec(),
        token_id: "tok1".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        last_seen_at: None,
    })
    .unwrap();

    let (link, mut wire) = Link::test_pair();
    let (ended, _) = tokio::sync::mpsc::unbounded_channel();
    let ctx = StreamCtx {
        handle: RelayHandle::default(),
        link,
        stream_id: 42,
        ended,
    };

    // Active device passes the post-register check.
    assert!(check_revocation_after_register(&ctx, &db, &key, "dev1").await);
    assert!(wire.try_recv().is_none());

    // Simulate device revoked during handshake before register_live.
    db.delete_relay_device("dev1").unwrap();
    assert!(!check_revocation_after_register(&ctx, &db, &key, "dev1").await);
    let (bytes, _) = wire.try_recv().expect("expected close frame");
    let frame = Frame::decode(&bytes).unwrap();
    assert_eq!(frame.kind, FrameType::Close);
    assert_eq!(frame.stream_id, 42);
    assert_eq!(&frame.payload[..2], &4403_u16.to_be_bytes());
}

#[test]
fn pairing_approval_does_not_overwrite_final_state_or_insert_device() {
    use super::RelayHandle;
    use super::pairing::PairState;
    use crate::db::{Database, RelayDeviceRecord};
    use crate::relay_proto::ids::unix_now;

    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("test.db")).unwrap();
    let handle = RelayHandle::default();
    let record = |id: &str, key: u8| RelayDeviceRecord {
        id: id.into(),
        name: "Phone".into(),
        platform: "ios".into(),
        public_key: vec![key; 32],
        token_id: format!("tok-{id}"),
        created_at: "2026-01-01T00:00:00Z".into(),
        last_seen_at: None,
    };
    let future = unix_now() + 60;

    // Canceled (Failed) while awaiting AddClientToken.
    handle.insert_test_pairing("p-failed", PairState::Failed, future);
    assert_eq!(
        handle.commit_approved_device("p-failed", &db, &record("d-failed", 1)),
        Err("error")
    );
    assert_eq!(handle.test_pairing_state("p-failed"), Some(PairState::Failed));

    // Expired while awaiting AddClientToken.
    handle.insert_test_pairing("p-expired", PairState::Expired, future);
    assert_eq!(
        handle.commit_approved_device("p-expired", &db, &record("d-expired", 2)),
        Err("expired")
    );
    assert_eq!(handle.test_pairing_state("p-expired"), Some(PairState::Expired));

    // Rejected while awaiting AddClientToken.
    handle.insert_test_pairing("p-rejected", PairState::Rejected, future);
    assert_eq!(
        handle.commit_approved_device("p-rejected", &db, &record("d-rejected", 3)),
        Err("rejected")
    );
    assert_eq!(handle.test_pairing_state("p-rejected"), Some(PairState::Rejected));

    // TTL passed even if state hasn't flipped yet.
    handle.insert_test_pairing("p-ttl", PairState::PendingApproval, unix_now() - 1);
    assert_eq!(
        handle.commit_approved_device("p-ttl", &db, &record("d-ttl", 4)),
        Err("expired")
    );
    assert_eq!(handle.test_pairing_state("p-ttl"), Some(PairState::Expired));

    assert!(db.list_relay_devices().unwrap().is_empty());

    // Active pairing commits atomically.
    handle.insert_test_pairing("p-ok", PairState::PendingApproval, future);
    assert_eq!(
        handle.commit_approved_device("p-ok", &db, &record("d-ok", 5)),
        Ok(())
    );
    assert_eq!(handle.test_pairing_state("p-ok"), Some(PairState::Approved));
    assert_eq!(db.list_relay_devices().unwrap().len(), 1);
}
