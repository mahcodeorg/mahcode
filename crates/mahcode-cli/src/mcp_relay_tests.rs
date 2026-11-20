//! Unit tests for `mcp_relay` — profile persistence, name validation, and URL helpers.

use super::*;

fn sample_profile() -> RelayProfile {
    RelayProfile {
        relay_url: "https://relay.example.com".to_string(),
        machine_id: "0123456789abcdef0123456789abcdef".to_string(),
        machine_name: "work-mac".to_string(),
        daemon_key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string(),
        device_private_key: "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB".to_string(),
        client_token: "secret-token-value".to_string(),
    }
}

#[test]
fn profile_save_and_load_round_trip_with_strict_permissions() {
    let temp = tempfile::tempdir().expect("tempdir");
    let profile_dir = temp.path().join("relay-clients");
    let profile = sample_profile();

    let path = save_profile_to_dir(&profile_dir, "work-mac_1.local", &profile).expect("save");
    assert_eq!(path, profile_dir.join("work-mac_1.local.json"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = std::fs::metadata(&profile_dir)
            .expect("dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);

        let file_mode = std::fs::metadata(&path)
            .expect("file metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(file_mode, 0o600);
    }

    let loaded = load_profile_from_dir(&profile_dir, "work-mac_1.local").expect("load");
    assert_eq!(loaded, profile);
}

#[test]
fn validate_profile_name_accepts_valid_and_rejects_unsafe() {
    assert_eq!(validate_profile_name("work-mac").unwrap(), "work-mac");
    assert_eq!(validate_profile_name("node_01.prod").unwrap(), "node_01.prod");

    for bad in [
        "",
        ".",
        "..",
        "../evil",
        "foo/bar",
        "foo\\bar",
        "a..b",
        "has space",
        "bad$name",
    ] {
        assert!(
            validate_profile_name(bad).is_err(),
            "expected '{bad}' to be rejected"
        );
    }
}

#[test]
fn default_profile_name_sanitizes_machine_labels() {
    assert_eq!(default_profile_name("Work MacBook Pro"), "Work-MacBook-Pro");
    assert_eq!(default_profile_name("../weird/name"), "weird-name");
    assert_eq!(default_profile_name("   ...   "), "relay");
}

#[test]
fn ws_base_converts_http_and_https_schemes() {
    assert_eq!(
        ws_base("https://relay.example.com").unwrap(),
        "wss://relay.example.com"
    );
    assert_eq!(
        ws_base("https://relay.example.com/").unwrap(),
        "wss://relay.example.com"
    );
    assert_eq!(
        ws_base("http://127.0.0.1:8080/").unwrap(),
        "ws://127.0.0.1:8080"
    );
    assert_eq!(
        ws_base("wss://relay.example.com").unwrap(),
        "wss://relay.example.com"
    );
    assert!(ws_base("ftp://relay.example.com").is_err());
    assert!(ws_base("relay.example.com").is_err());
}
