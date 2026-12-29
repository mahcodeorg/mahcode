use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use serde_json::json;

use super::servers::{
    DEFAULT_SERVER_ID, DEFAULT_SERVER_NAME, DEFAULT_SERVER_URL, KeychainVault, MemoryVault,
    SERVERS_BROKEN_FILE, SERVERS_FILE, ServerDraft, ServerList, TOKEN_TRANSPORT_MESSAGE, Token,
    TokenVault, can_send_token, load, normalize_base_url, resolve_token, save, store_token,
    validate_draft,
};

fn test_dir(label: &str) -> PathBuf {
    let root = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/tmp"));
    let dir = root
        .join("servers-tests")
        .join(format!("{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create test dir");
    dir
}

#[test]
fn normalize_base_url_matches_spec() {
    assert_eq!(normalize_base_url(""), "");
    assert_eq!(normalize_base_url("   "), "");
    assert_eq!(
        normalize_base_url("192.168.1.10:4040"),
        "http://192.168.1.10:4040"
    );
    assert_eq!(
        normalize_base_url("https://example.com///"),
        "https://example.com"
    );
    assert_eq!(
        normalize_base_url("  https://host/sub/  "),
        "https://host/sub"
    );
}

#[test]
fn can_send_token_policy() {
    assert!(can_send_token("https://example.com"));
    assert!(can_send_token("HTTPS://EXAMPLE.COM/api"));
    assert!(can_send_token("wss://example.com/ws"));
    assert!(can_send_token("http://localhost:4040"));
    assert!(can_send_token("http://127.0.0.1:4040"));
    assert!(can_send_token("http://[::1]:4040"));
    assert!(can_send_token("ws://localhost:4040/ws"));
    assert!(can_send_token("http://user@127.0.0.1:4040"));

    assert!(!can_send_token("http://192.168.1.10:4040"));
    assert!(!can_send_token("http://example.com"));
    assert!(!can_send_token("http://localhost.evil.com"));
    assert!(!can_send_token("http://127.0.0.1.nip.io"));
    assert!(!can_send_token("http://127.0.0.1@evil.com"));
    assert!(!can_send_token("http://evil.com/localhost"));
    assert!(!can_send_token("ftp://example.com"));
    assert!(!can_send_token("not a url"));
}

#[test]
fn validate_draft_rules() {
    let ok = ServerDraft {
        name: "Home".into(),
        base_url: "https://home.example".into(),
        token: Some("secret".into()),
        remember_token: true,
    };
    assert_eq!(validate_draft(&ok), None);

    let no_name = ServerDraft {
        name: "  ".into(),
        base_url: "http://127.0.0.1:4040".into(),
        ..Default::default()
    };
    assert_eq!(validate_draft(&no_name), Some("Name is required."));

    let no_url = ServerDraft {
        name: "Box".into(),
        base_url: " ".into(),
        ..Default::default()
    };
    assert_eq!(validate_draft(&no_url), Some("Base URL is required."));

    let bad_scheme = ServerDraft {
        name: "Box".into(),
        base_url: "ftp://example.com".into(),
        ..Default::default()
    };
    assert_eq!(
        validate_draft(&bad_scheme),
        Some("Base URL must use http or https.")
    );

    let insecure_token = ServerDraft {
        name: "LAN".into(),
        base_url: "192.168.1.5:4040".into(),
        token: Some("tok".into()),
        remember_token: false,
    };
    assert_eq!(
        validate_draft(&insecure_token),
        Some(TOKEN_TRANSPORT_MESSAGE)
    );
}

#[test]
fn missing_file_returns_local_default() {
    let dir = test_dir("missing");
    let list = load(&dir.join("servers.json"));
    assert_eq!(list.servers.len(), 1);
    assert_eq!(list.servers[0].id, DEFAULT_SERVER_ID);
    assert_eq!(list.servers[0].name, DEFAULT_SERVER_NAME);
    assert_eq!(list.servers[0].base_url, DEFAULT_SERVER_URL);
    assert_eq!(list.selected.as_deref(), Some(DEFAULT_SERVER_ID));
}

#[test]
fn broken_file_is_preserved_and_defaults_to_local() {
    let dir = test_dir("broken");
    let path = dir.join("servers.json");
    std::fs::write(&path, "{ not valid json").unwrap();

    let list = load(&path);
    assert_eq!(list.servers.len(), 1);
    assert_eq!(list.servers[0].id, DEFAULT_SERVER_ID);
    assert!(!path.exists());
    let broken = dir.join(SERVERS_BROKEN_FILE);
    assert_eq!(std::fs::read_to_string(broken).unwrap(), "{ not valid json");
}

#[test]
fn file_that_is_not_text_is_preserved_too() {
    let dir = test_dir("not-text");
    let path = dir.join(SERVERS_FILE);
    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(load(&path), ServerList::default());
    assert_eq!(
        std::fs::read(dir.join(SERVERS_BROKEN_FILE)).unwrap(),
        [0xff, 0xfe, 0x00]
    );
}

#[test]
fn save_sets_0600_strips_tokens_and_preserves_unknown_and_relay_entries() {
    let dir = test_dir("roundtrip");
    let path = dir.join("servers.json");
    let raw = json!({
        "selected": "relay-1",
        "future_top_level": { "enabled": true },
        "servers": [
            {
                "id": "direct-1",
                "name": "Office",
                "base_url": "https://office.example",
                "has_token": true,
                "remember_token": true,
                "token": "LEAK-ME-NOT",
                "custom_flag": 42
            },
            {
                "id": "relay-1",
                "name": "Laptop",
                "base_url": "https://relay.example/v1/connect/m1",
                "kind": "relay",
                "relay": {
                    "relayUrl": "https://relay.example",
                    "machineId": "m1",
                    "daemonKey": "pk",
                    "deviceId": "d1"
                },
                "relaySecrets": { "clientToken": "SECRET" },
                "has_token": true,
                "remember_token": true
            }
        ]
    });
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();

    let mut list = load(&path);
    assert!(list.update(
        "relay-1",
        &ServerDraft {
            name: "Work Laptop".into(),
            base_url: "https://ignored.example".into(),
            token: Some("should-ignore".into()),
            remember_token: false,
        }
    ));
    save(&path, &list).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let saved_text = std::fs::read_to_string(&path).unwrap();
    assert!(!saved_text.contains("LEAK-ME-NOT"));
    assert!(!saved_text.contains("SECRET"));
    assert!(!saved_text.contains("should-ignore"));

    let reparsed: serde_json::Value = serde_json::from_str(&saved_text).unwrap();
    assert_eq!(reparsed["future_top_level"]["enabled"], true);
    assert_eq!(reparsed["servers"][0]["custom_flag"], 42);
    assert_eq!(reparsed["servers"][1]["name"], "Work Laptop");
    assert_eq!(reparsed["servers"][1]["kind"], "relay");
    assert_eq!(reparsed["servers"][1]["relay"]["machineId"], "m1");
}

#[test]
fn add_update_select_remove_servers() {
    let mut list = ServerList::default();
    list.add(
        &ServerDraft {
            name: "Mini".into(),
            base_url: "https://mini.example/".into(),
            token: Some("t1".into()),
            remember_token: true,
        },
        "mini".into(),
    );
    assert_eq!(list.servers.len(), 2);
    assert!(list.select("mini"));
    assert_eq!(list.selected_server().unwrap().id, "mini");
    assert!(list.servers[1].has_token);

    assert!(list.update(
        "mini",
        &ServerDraft {
            name: "Mac Mini".into(),
            base_url: "https://mini.local".into(),
            token: None,
            remember_token: false,
        }
    ));
    assert_eq!(list.servers[1].name, "Mac Mini");
    assert!(!list.servers[1].has_token);

    assert!(list.remove("mini"));
    assert_eq!(list.selected.as_deref(), Some(DEFAULT_SERVER_ID));
}

#[test]
fn token_never_appears_in_debug_output() {
    let secret = "sk-super-secret-value-9876";
    let token = Token::new(secret);
    assert!(!format!("{token:?}").contains(secret));

    let draft = ServerDraft {
        name: "Prod".into(),
        base_url: "https://prod.example".into(),
        token: Some(secret.into()),
        remember_token: true,
    };
    assert!(!format!("{draft:?}").contains(secret));

    let vault = MemoryVault::new();
    vault.write("prod", &token).unwrap();
    assert!(!format!("{vault:?}").contains(secret));
}

#[test]
fn memory_vault_and_remember_flag() {
    let vault = MemoryVault::new();
    let mut session = HashMap::new();
    let mut list = ServerList::default();
    let s = list
        .add(
            &ServerDraft {
                name: "Rem".into(),
                base_url: "https://rem.example".into(),
                token: Some("tok-1".into()),
                remember_token: true,
            },
            "rem".into(),
        )
        .clone();

    store_token(&vault, &mut session, "rem", Some(Token::new("tok-1")), true).unwrap();
    assert_eq!(vault.read("rem").unwrap().unwrap().expose(), "tok-1");
    assert_eq!(
        resolve_token(&vault, &session, &s)
            .unwrap()
            .unwrap()
            .expose(),
        "tok-1"
    );

    // Switching remember_token to false keeps it in memory and deletes from vault.
    store_token(
        &vault,
        &mut session,
        "rem",
        Some(Token::new("tok-2")),
        false,
    )
    .unwrap();
    assert!(vault.read("rem").unwrap().is_none());
    assert_eq!(
        resolve_token(&vault, &session, &s)
            .unwrap()
            .unwrap()
            .expose(),
        "tok-2"
    );

    // Clearing removes from both.
    store_token(&vault, &mut session, "rem", None, false).unwrap();
    assert!(session.is_empty());
    assert!(vault.read("rem").unwrap().is_none());
}

#[test]
fn keychain_vault_wrapper_with_rune_memory_store() {
    let creds = rune::credentials::Credentials::memory();
    let vault = KeychainVault::from_credentials("test.mahcode.servers", creds);
    assert!(vault.read("a").unwrap().is_none());

    vault.write("a", &Token::new("alpha")).unwrap();
    vault.write("b", &Token::new("beta")).unwrap();
    assert_eq!(vault.read("a").unwrap().unwrap().expose(), "alpha");
    assert_eq!(vault.read("b").unwrap().unwrap().expose(), "beta");

    vault.delete("a").unwrap();
    assert!(vault.read("a").unwrap().is_none());
    assert_eq!(vault.read("b").unwrap().unwrap().expose(), "beta");
}
