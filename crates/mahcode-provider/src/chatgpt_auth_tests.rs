//! Credential storage and scope tests use only synthetic test values.

use super::*;

fn fake_credentials() -> ChatGptCredentials {
    ChatGptCredentials {
        client_id: "oaiapp_test_client".into(),
        ext_agent_host_id: "urn:uuid:test-host".into(),
        subject: "test-subject".into(),
        email: Some("test@example.invalid".into()),
        id_token: "synthetic.test.id-token".into(),
        access_token: "synthetic-test-access-token".into(),
        refresh_token: "synthetic-test-refresh-token".into(),
        scopes: vec![REQUIRED_SCOPE.into(), "openid".into()],
        expires_at: now_seconds() + 3600,
    }
}

#[test]
fn credential_storage_round_trips_and_logout_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chatgpt-auth.json");
    let credentials = fake_credentials();
    write_credentials(&path, &credentials).unwrap();
    assert_eq!(
        read_credentials(&path).unwrap().unwrap().subject,
        "test-subject"
    );
    assert_eq!(
        credential_status(dir.path()).unwrap(),
        Some(("test@example.invalid".into(), true))
    );
    assert!(logout(dir.path()).unwrap());
    assert!(read_credentials(&path).unwrap().is_none());
    assert!(!logout(dir.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn credential_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chatgpt-auth.json");
    write_credentials(&path, &fake_credentials()).unwrap();
    assert_eq!(
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[cfg(unix)]
#[test]
fn credential_read_rejects_group_or_world_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chatgpt-auth.json");
    write_credentials(&path, &fake_credentials()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        matches!(read_credentials(&path), Err(ChatGptAuthError::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied)
    );
}

#[test]
fn status_reports_missing_credentials_without_creating_anything() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(credential_status(dir.path()).unwrap(), None);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn audience_accepts_single_and_multiple_audiences() {
    assert!(audience_contains(&serde_json::json!("client"), "client"));
    assert!(audience_contains(
        &serde_json::json!(["other", "client"]),
        "client"
    ));
    assert!(!audience_contains(&serde_json::json!(["other"]), "client"));
}
