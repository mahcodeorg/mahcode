use std::path::PathBuf;

use mahcode_app::model::{
    app_id::FINAL_APP_ID,
    legacy_servers::{self, Credential},
    servers::{self, MemoryVault, ServerList, Token, TokenVault},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        Self(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../.tmp/carry-over/tests")
                .join(format!("saved-servers-{}", uuid::Uuid::new_v4())),
        )
    }

    fn path(&self) -> PathBuf {
        self.0.join(servers::SERVERS_FILE)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const DIRECT: &str = r#"[
    {"id":"alpha","name":"First","baseUrl":"https://first.example","hasToken":true},
    {"id":"beta","name":"Second","baseUrl":"https://second.example/","rememberToken":true,
     "token":"invented-inline","unknown":{"possiblySecret":"discard-me"}},
    {"id":"malformed","name":"Broken","baseUrl":42},
    {"id":"unknown","name":"Unknown","baseUrl":"https://unknown.example","kind":"new"},
    {"id":"gamma","name":"Third","baseUrl":"https://third.example"}
]"#;

#[test]
fn imports_direct_servers_and_selected_id_once() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let vault = MemoryVault::new();
    let entries = legacy_servers::parse(DIRECT);
    let mut reads = 0;
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        ServerList::default(),
        &entries,
        Some("beta"),
        &vault,
        |account, _| {
            reads += 1;
            assert_eq!(account, "mahcode.token.v1.alpha");
            Credential::Found(Token::new("invented-keychain"))
        },
    )
    .unwrap();
    let list = servers::load(&path);
    assert_eq!(list.selected.as_deref(), Some("beta"));
    assert_eq!(
        list.servers
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["First", "Second", "Third"]
    );
    assert_eq!(list.servers[1].base_url, "https://second.example");
    for id in ["alpha", "beta"] {
        assert!(vault.read(id).unwrap().is_some());
    }
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        list,
        &entries,
        Some("gamma"),
        &vault,
        |_, _| panic!("completed import read the legacy vault"),
    )
    .unwrap();
    assert_eq!(reads, 1);
    let file = std::fs::read_to_string(path).unwrap();
    assert!(!file.contains("invented-") && !file.contains("discard-me"));
    assert!(!format!("{entries:?}").contains("invented-inline"));
}

#[test]
fn retries_credential_for_unchanged_row_without_resurrecting_removed_rows() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let vault = MemoryVault::new();
    let entries = legacy_servers::parse(DIRECT);
    let interrupted = std::panic::catch_unwind(|| {
        legacy_servers::apply(
            FINAL_APP_ID,
            &path,
            ServerList::default(),
            &entries,
            Some("beta"),
            &vault,
            |_, _| {
                panic!("simulated interruption");
            },
        )
        .unwrap();
    });
    assert!(interrupted.is_err());
    let mut list = servers::load(&path);
    assert_eq!(list.servers.len(), 3);
    list.remove("beta");
    list.select("gamma");
    servers::save(&path, &list).unwrap();
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        list,
        &entries,
        Some("beta"),
        &vault,
        |_, _| Credential::Retry,
    )
    .unwrap();
    let list = servers::load(&path);
    assert!(legacy_servers::needed(FINAL_APP_ID, &list));
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        list,
        &entries,
        Some("beta"),
        &vault,
        |_, _| Credential::Found(Token::new("invented-retry")),
    )
    .unwrap();
    let list = servers::load(&path);
    assert_eq!(list.servers.len(), 2);
    assert_eq!(list.selected.as_deref(), Some("gamma"));
    assert!(vault.read("alpha").unwrap().is_some());
    assert!(vault.read("beta").unwrap().is_none());
    assert!(!legacy_servers::needed(FINAL_APP_ID, &list));
}

#[test]
fn preserves_existing_rows_and_credentials_and_imports_relay() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let vault = MemoryVault::new();
    vault
        .write("saved", &Token::new("invented-existing"))
        .unwrap();
    let existing: ServerList = serde_json::from_str(r#"{
        "selected":"saved",
        "servers":[{"id":"saved","name":"Keep","base_url":"https://first.example:443/","has_token":true}]
    }"#).unwrap();
    let data = r#"[
        {"id":"alpha","name":"Skip address","baseUrl":"https://first.example","hasToken":true},
        {"id":"saved","name":"Skip ID","baseUrl":"https://elsewhere.example","hasToken":true},
        {"id":"relay","name":"Pair","baseUrl":"https://relay.example/v1/connect/machine","kind":"relay",
         "relay":{"relayUrl":"https://relay.example","machineId":"machine","deviceId":"device",
                  "daemonKey":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}
    ]"#;
    let entries = legacy_servers::parse(data);
    let secrets = Token::new(
        r#"{"clientToken":"invented-relay","devicePrivateKey":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}"#,
    );
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        existing,
        &entries,
        Some("relay"),
        &vault,
        |account, _| {
            assert_eq!(account, "mahcode.relay.v1.relay");
            Credential::Found(secrets.clone())
        },
    )
    .unwrap();
    let list = servers::load(&path);
    assert_eq!(list.selected.as_deref(), Some("saved"));
    assert_eq!(list.servers.len(), 2);
    assert_eq!(list.servers[0].name, "Keep");
    assert!(list.servers[1].relay_info().is_some());
    assert!(
        vault
            .read("saved")
            .unwrap()
            .is_some_and(|t| t.expose() == "invented-existing")
    );
    assert!(vault.read("relay").unwrap().is_some_and(|t| t == secrets));
    let file = std::fs::read_to_string(path).unwrap();
    assert!(!file.contains("invented-") && !file.contains("devicePrivateKey"));
}

#[test]
fn handles_broken_lists_absent_credentials_and_other_app_ids() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let vault = MemoryVault::new();
    assert!(legacy_servers::parse("invalid").is_empty());
    let entries = legacy_servers::parse(DIRECT);
    for id in ["mahcode-app", "dev.mahcode.native"] {
        legacy_servers::apply(
            id,
            &path,
            ServerList::default(),
            &entries,
            None,
            &vault,
            |_, _| {
                panic!("inactive app read the legacy vault");
            },
        )
        .unwrap();
        assert!(!path.exists());
    }
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        ServerList::default(),
        &entries,
        None,
        &vault,
        |_, _| Credential::Missing,
    )
    .unwrap();
    let list = servers::load(&path);
    assert!(list.servers[0].has_token);
    assert!(vault.read("alpha").unwrap().is_none());
    assert!(!legacy_servers::needed(FINAL_APP_ID, &list));
}

#[cfg(target_os = "macos")]
#[test]
fn reads_invented_macos_login_keychain_item() {
    use servers::KeychainVault;
    use std::ffi::{CString, c_char, c_void};

    unsafe extern "C" {
        fn legacy_apple_credential(
            account: *const c_char,
            service: *const c_char,
            protection: bool,
            context: *mut c_void,
            receive: unsafe extern "C" fn(*mut c_void, *const u8, usize),
        ) -> i32;
    }
    unsafe extern "C" fn receive(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: this test owns the exclusive result slot and the bridge lends the data.
        unsafe {
            *context.cast::<bool>() = std::slice::from_raw_parts(bytes, len) == b"invented-ci-token"
        };
    }
    let service = format!("dev.mahcode.ci.{}", uuid::Uuid::new_v4());
    let account = c"mahcode.token.v1.fixture";
    let vault =
        KeychainVault::from_credentials(service.clone(), rune::credentials::Credentials::system());
    let account_name = account.to_str().unwrap();
    vault
        .write(account_name, &Token::new("invented-ci-token"))
        .unwrap();
    let service = CString::new(service).unwrap();
    let mut matched = false;
    // SAFETY: C strings and exclusive callback context remain live throughout this call.
    let status = unsafe {
        legacy_apple_credential(
            account.as_ptr(),
            service.as_ptr(),
            false,
            (&mut matched as *mut bool).cast(),
            receive,
        )
    };
    vault.delete(account_name).unwrap();
    assert_eq!(status, 0);
    assert!(matched);
}

#[test]
fn preserves_legacy_accounts_that_share_an_address() {
    let entries = legacy_servers::parse(
        r#"[
            {"id":"one","name":"First account","baseUrl":"https://shared.example","hasToken":true},
            {"id":"two","name":"Second account","baseUrl":"https://shared.example","hasToken":true}
        ]"#,
    );
    let mut list = ServerList::default();
    let pending = legacy_servers::merge(&mut list, &entries, Some("two"));
    assert_eq!(list.selected.as_deref(), Some("two"));
    assert_eq!(list.servers.len(), 2);
    assert_eq!(pending.len(), 2);
}

#[test]
fn saves_late_dialog_reply_without_retrying_that_account() {
    use std::{
        sync::{Arc, mpsc},
        time::Duration,
    };

    let fixture = Fixture::new();
    let path = fixture.path();
    let vault = Arc::new(MemoryVault::new());
    let entries = legacy_servers::parse(
        r#"[
        {"id":"alpha","name":"First","baseUrl":"https://first.example","hasToken":true},
        {"id":"later","name":"Next","baseUrl":"https://next.example","hasToken":true}
    ]"#,
    );
    let (answer_tx, answer_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let mut answer_rx = Some(answer_rx);
    let mut done_tx = Some(done_tx);
    legacy_servers::apply(
        FINAL_APP_ID,
        &path,
        ServerList::default(),
        &entries,
        None,
        vault.as_ref(),
        |account, row| {
            if account.ends_with(".later") {
                return Credential::Retry;
            }
            let (answer, done) = (answer_rx.take().unwrap(), done_tx.take().unwrap());
            let (path, row, vault) = (path.clone(), row.clone(), Arc::clone(&vault));
            legacy_servers::read_with_late_reply(
                Duration::from_millis(5),
                move || answer.recv_timeout(Duration::from_secs(2)).unwrap(),
                move |reply| {
                    legacy_servers::save_late(&path, &row, reply, |id, token| {
                        assert!(vault.read(id).unwrap().is_none());
                        vault.write(id, token).unwrap();
                    });
                    done.send(()).unwrap();
                },
            )
        },
    )
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(legacy_servers::needed(FINAL_APP_ID, &servers::load(&path)));
    assert!(vault.read("alpha").unwrap().is_none());
    answer_tx
        .send(Credential::Found(Token::new("invented-late")))
        .unwrap();
    done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        vault
            .read("alpha")
            .unwrap()
            .is_some_and(|t| t.expose() == "invented-late")
    );
    assert!(std::fs::read(path).unwrap() == before);
}
