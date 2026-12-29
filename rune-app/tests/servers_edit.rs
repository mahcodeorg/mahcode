//! Tests for adding, editing, removing, and connecting to saved servers off the UI thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::connection::Updater;
use mahcode_app::model::servers::{self, Server, ServerDraft, ServerList, Token, TokenVault};
use mahcode_app::ui::{
    AddServerOutcome, State, TOKEN_KEYCHAIN_SAVE_ERROR, TOKEN_NOT_REMEMBERED, TokenEdit,
    UpdateServerOutcome, token_read_error,
};

type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut rune::Tx>) + Send>;

const PATIENCE: Duration = Duration::from_secs(3);

fn test_dir(label: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("servers-edit")
        .join(format!("{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn server_entry(id: &str, name: &str, url: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    }
}

fn make_state() -> (State, mpsc::Receiver<UpdateFn>) {
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("Local".into(), unused_tx);
    state.updater = Some(updater);
    (state, upd_rx)
}

fn drain_until(
    rx: &mpsc::Receiver<UpdateFn>,
    state: &mut State,
    mut done: impl FnMut(&State) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    while !done(state) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            panic!("timed out waiting for expected state");
        }
        if let Ok(f) = rx.recv_timeout(left.min(Duration::from_millis(50))) {
            f(state, None);
        }
    }
}

/// Configurable test vault that can sleep per key and/or fail reads/writes/deletes.
struct StubVault {
    tokens: Mutex<HashMap<String, Token>>,
    delays: Mutex<HashMap<String, Duration>>,
    fail_write: Mutex<bool>,
    fail_read: Mutex<Option<String>>,
    deleted: Mutex<Vec<String>>,
}

impl StubVault {
    fn new() -> Self {
        Self {
            tokens: Mutex::new(HashMap::new()),
            delays: Mutex::new(HashMap::new()),
            fail_write: Mutex::new(false),
            fail_read: Mutex::new(None),
            deleted: Mutex::new(Vec::new()),
        }
    }

    fn set_token(&self, id: &str, token: &str) {
        self.tokens
            .lock()
            .unwrap()
            .insert(id.into(), Token::new(token));
    }

    fn set_delay(&self, id: &str, delay: Duration) {
        self.delays.lock().unwrap().insert(id.into(), delay);
    }

    fn was_deleted(&self, id: &str) -> bool {
        self.deleted.lock().unwrap().iter().any(|k| k == id)
    }
}

impl TokenVault for StubVault {
    fn read(&self, server_id: &str) -> Result<Option<Token>, String> {
        let delay = self.delays.lock().unwrap().get(server_id).copied();
        if let Some(d) = delay {
            std::thread::sleep(d);
        }
        if let Some(err) = self.fail_read.lock().unwrap().clone() {
            return Err(err);
        }
        Ok(self.tokens.lock().unwrap().get(server_id).cloned())
    }

    fn write(&self, server_id: &str, token: &Token) -> Result<(), String> {
        if *self.fail_write.lock().unwrap() {
            return Err("locked".into());
        }
        self.tokens
            .lock()
            .unwrap()
            .insert(server_id.into(), token.clone());
        Ok(())
    }

    fn delete(&self, server_id: &str) -> Result<(), String> {
        self.deleted.lock().unwrap().push(server_id.into());
        self.tokens.lock().unwrap().remove(server_id);
        Ok(())
    }
}

#[test]
fn token_edit_debug_redacts_secret() {
    let secret = "sk-never-print-this-token-1234";
    let edit = TokenEdit::Set(Token::new(secret));
    assert!(!format!("{edit:?}").contains(secret));
}

#[test]
fn add_server_persists_and_surfaces_keychain_save_failure() {
    let dir = test_dir("add-fail");
    let path = dir.join("servers.json");
    let (mut state, upd_rx) = make_state();
    let vault = Arc::new(StubVault::new());
    *vault.fail_write.lock().unwrap() = true;
    state.set_token_vault(vault);
    state.servers_path = Some(path.clone());

    let outcome = state.add_server(ServerDraft {
        name: "Prod".into(),
        base_url: "https://prod.example".into(),
        token: Some("tok-secret".into()),
        remember_token: true,
    });
    let id = match outcome {
        AddServerOutcome::Added { id } => id,
        other => panic!("unexpected outcome: {other:?}"),
    };

    assert_eq!(servers::load(&path).servers.len(), 2);
    // Token is kept in memory for this run even when keychain save fails.
    assert_eq!(
        state.session_tokens.get(&id).map(Token::expose),
        Some("tok-secret")
    );
    drain_until(&upd_rx, &mut state, |s| s.server_error.is_some());
    assert_eq!(
        state.server_error,
        Some((id, TOKEN_KEYCHAIN_SAVE_ERROR.to_owned()))
    );
}

#[test]
fn add_server_reverts_when_servers_file_cannot_be_written() {
    let dir = test_dir("bad-path");
    // Point servers_path at an existing directory so write fails deterministically.
    let (mut state, _upd_rx) = make_state();
    state.servers_path = Some(dir);
    let before = state.servers.servers.len();

    let outcome = state.add_server(ServerDraft {
        name: "Broken".into(),
        base_url: "http://host.example:4040".into(),
        token: None,
        remember_token: false,
    });
    assert!(matches!(outcome, AddServerOutcome::Error(_)));
    assert_eq!(state.servers.servers.len(), before);
    assert!(state.server_error.is_some());
}

#[test]
fn update_name_only_keeps_token_and_does_not_reconnect() {
    let dir = test_dir("name-only");
    let path = dir.join("servers.json");
    let (mut state, _upd_rx) = make_state();
    let vault = Arc::new(StubVault::new());
    vault.set_token("a", "tok-a");
    state.set_token_vault(Arc::clone(&vault) as Arc<dyn TokenVault>);
    state.servers_path = Some(path.clone());

    let mut srv = server_entry("a", "Alpha", "https://alpha.example");
    srv.has_token = true;
    srv.remember_token = true;
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![srv],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
    state.session_tokens.insert("a".into(), Token::new("tok-a"));
    state.generation = 7;

    let res = state.update_server(
        "a",
        ServerDraft {
            name: "Alpha Renamed".into(),
            base_url: "https://alpha.example".into(),
            token: None,
            remember_token: true,
        },
        TokenEdit::Keep,
    );
    assert_eq!(
        res,
        UpdateServerOutcome::Updated {
            token_cleared: false
        }
    );
    assert_eq!(state.generation, 7);
    assert_eq!(state.source_name, "Alpha Renamed");
    assert!(state.servers.servers[0].has_token);
    assert_eq!(
        state.session_tokens.get("a").map(Token::expose),
        Some("tok-a")
    );
    assert!(!vault.was_deleted("a"));
    assert_eq!(servers::load(&path).servers[0].name, "Alpha Renamed");
}

#[test]
fn update_origin_change_forces_token_clear_and_reports_it() {
    let dir = test_dir("origin-change");
    let path = dir.join("servers.json");
    let (mut state, upd_rx) = make_state();
    let vault = Arc::new(StubVault::new());
    vault.set_token("a", "tok-a");
    state.set_token_vault(Arc::clone(&vault) as Arc<dyn TokenVault>);
    state.servers_path = Some(path);

    let mut srv = server_entry("a", "Alpha", "https://alpha.example:443");
    srv.has_token = true;
    srv.remember_token = true;
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![srv],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
    state.session_tokens.insert("a".into(), Token::new("tok-a"));
    state.draft.text = "old address draft".into();
    state.generation = 1;

    let res = state.update_server(
        "a",
        ServerDraft {
            name: "Alpha".into(),
            base_url: "https://other.example:443".into(),
            token: None,
            remember_token: true,
        },
        TokenEdit::Keep,
    );
    assert_eq!(
        res,
        UpdateServerOutcome::Updated {
            token_cleared: true
        }
    );
    assert!(!state.servers.servers[0].has_token);
    assert!(!state.session_tokens.contains_key("a"));
    // Active server origin change counts as a switch: drafts cleared, generation bumped.
    assert!(state.generation > 1);
    assert!(state.draft.text.is_empty());

    let deadline = Instant::now() + PATIENCE;
    while !vault.was_deleted("a") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(vault.was_deleted("a"));
    drop(upd_rx);
    state.connection.take();
}

#[test]
fn remove_server_guards_last_deletes_token_and_switches_when_active() {
    let dir = test_dir("remove");
    let path = dir.join("servers.json");
    let (mut state, _upd_rx) = make_state();
    let vault = Arc::new(StubVault::new());
    vault.set_token("a", "tok-a");
    state.set_token_vault(Arc::clone(&vault) as Arc<dyn TokenVault>);
    state.servers_path = Some(path);

    let mut a = server_entry("a", "Alpha", "http://127.0.0.1:1");
    a.has_token = true;
    a.remember_token = true;
    let b = server_entry("b", "Beta", "http://127.0.0.1:2");
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![a, b],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());

    assert!(state.remove_server("a"));
    assert_eq!(state.active_server_id.as_deref(), Some("b"));
    assert_eq!(state.servers.servers.len(), 1);
    // Last remaining server cannot be removed.
    assert!(!state.remove_server("b"));
    assert_eq!(state.servers.servers.len(), 1);

    let deadline = Instant::now() + PATIENCE;
    while !vault.was_deleted("a") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(vault.was_deleted("a"));
    state.connection.take();
}

#[test]
fn connect_to_sleeping_vault_returns_immediately_and_supersedes_late_answer() {
    let (mut state, upd_rx) = make_state();
    let vault = Arc::new(StubVault::new());
    vault.set_token("slow", "tok-slow");
    vault.set_token("fast", "tok-fast");
    vault.set_delay("slow", Duration::from_millis(250));
    vault.set_delay("fast", Duration::from_millis(20));
    state.set_token_vault(vault);

    let mut slow = server_entry("slow", "Slow", "http://127.0.0.1:1");
    slow.has_token = true;
    slow.remember_token = true;
    let mut fast = server_entry("fast", "Fast", "http://127.0.0.1:2");
    fast.has_token = true;
    fast.remember_token = true;
    let cur = server_entry("cur", "Current", "http://127.0.0.1:3");
    state.servers = ServerList {
        selected: Some("cur".into()),
        servers: vec![cur, slow, fast],
        extra: Default::default(),
    };
    state.active_server_id = Some("cur".into());

    let start = Instant::now();
    state.connect_to("slow");
    assert!(
        start.elapsed() < Duration::from_millis(50),
        "connect_to blocked the UI thread for {:?}",
        start.elapsed()
    );
    assert_eq!(state.connecting_to.as_deref(), Some("slow"));

    // Second click supersedes the first.
    state.connect_to("fast");
    assert_eq!(state.connecting_to.as_deref(), Some("fast"));

    drain_until(&upd_rx, &mut state, |s| {
        s.active_server_id.as_deref() == Some("fast")
    });
    assert!(state.connecting_to.is_none());

    // Wait past slow's completion and drain any queued updates; fast must remain active.
    std::thread::sleep(Duration::from_millis(320));
    while let Ok(f) = upd_rx.try_recv() {
        f(&mut state, None);
    }
    assert_eq!(state.active_server_id.as_deref(), Some("fast"));
    state.connection.take();
}

#[test]
fn connect_to_reports_missing_and_failing_vault_tokens() {
    let (mut state, upd_rx) = make_state();
    let vault = Arc::new(StubVault::new());
    state.set_token_vault(Arc::clone(&vault) as Arc<dyn TokenVault>);

    let mut missing = server_entry("miss", "Missing", "http://127.0.0.1:1");
    missing.has_token = true;
    missing.remember_token = true;
    let cur = server_entry("cur", "Current", "http://127.0.0.1:3");
    state.servers = ServerList {
        selected: Some("cur".into()),
        servers: vec![cur, missing],
        extra: Default::default(),
    };
    state.active_server_id = Some("cur".into());

    state.connect_to("miss");
    drain_until(&upd_rx, &mut state, |s| s.server_error.is_some());
    assert_eq!(state.active_server_id.as_deref(), Some("cur"));
    assert_eq!(
        state.server_error,
        Some(("miss".into(), TOKEN_NOT_REMEMBERED.to_owned()))
    );

    // Keychain read failure reports its own error without switching.
    *vault.fail_read.lock().unwrap() = Some("keychain denied".into());
    state.connect_to("miss");
    drain_until(&upd_rx, &mut state, |s| {
        s.server_error
            .as_ref()
            .is_some_and(|(_, m)| m.contains("keychain denied"))
    });
    assert_eq!(state.active_server_id.as_deref(), Some("cur"));
    assert_eq!(
        state.server_error,
        Some(("miss".into(), token_read_error("keychain denied")))
    );
}

#[test]
fn connect_to_asks_before_dropping_attachments() {
    let (mut state, _upd_rx) = make_state();
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![
            server_entry("a", "Alpha", "http://127.0.0.1:1"),
            server_entry("b", "Beta", "http://127.0.0.1:2"),
        ],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
    let mut files = mahcode_app::model::composer_attachments::ChatAttachments::default();
    files.items.push(
        mahcode_app::model::composer_attachments::ComposerAttachment {
            id: "att-1".into(),
            name: "note.txt".into(),
            size: 1,
            kind: mahcode_app::model::composer_attachments::AttachmentKind::Preparing,
            phase: mahcode_app::model::composer_attachments::UploadPhase::Ready,
            progress: 0.0,
            stored: None,
            upload_id: None,
        },
    );
    state.attachments.insert("sess-1".into(), files);

    state.connect_to("b");
    assert_eq!(state.active_server_id.as_deref(), Some("a"));
    assert_eq!(state.confirm_switch, Some(("b".into(), 1)));
    state.confirm_pending_switch();
    assert_eq!(state.active_server_id.as_deref(), Some("b"));
    assert!(state.confirm_switch.is_none());
    state.connection.take();
}
