//! Headless UI tests for the server switcher bar, menu, forms, manage dialog, and auth notice.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::auth::{AuthState, TOKEN_REJECTED_MESSAGE, now_ms};
use mahcode_app::model::composer_attachments::{
    AttachmentKind, ChatAttachments, ComposerAttachment, UploadPhase,
};
use mahcode_app::model::probes::Probe;
use mahcode_app::model::servers::{Server, Token};
use mahcode_app::model::source::Source;
use mahcode_app::ui::servers::{ServerFormState, bar, form, manage};
use mahcode_app::ui::{self, Request, State, TOKEN_NOT_REMEMBERED, TokenEdit};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 800.0);
const NARROW: (f32, f32) = (390.0, 760.0);

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("servers_ui_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Gardener", "description": "Looks after plants",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), json!([]).to_string()).unwrap();
    Source::Fixtures(dir)
}

fn server(id: &str, name: &str, url: &str, has_token: bool, remember_token: bool) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token,
        remember_token,
        extra: BTreeMap::new(),
    }
}

fn relay_server(id: &str, name: &str) -> Server {
    let mut extra = BTreeMap::new();
    extra.insert("kind".into(), Value::String("relay".into()));
    Server {
        id: id.into(),
        name: name.into(),
        base_url: "https://office.example".into(),
        has_token: true,
        remember_token: true,
        extra,
    }
}

struct Harness {
    rt: Runtime<State>,
    _requests: Receiver<Request>,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), setup: impl FnOnce(&mut State)) -> Harness {
        let source = fixtures(name);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.servers.servers = vec![
            server("s1", "Local", "http://127.0.0.1:4040", false, false),
            server(
                "s2",
                "Workstation",
                "https://workstation.example",
                false,
                false,
            ),
            relay_server("s3", "Office Mac (via relay)"),
        ];
        state.servers.selected = Some("s1".into());
        state.active_server_id = Some("s1".into());
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        setup(&mut state);
        let mut spec = AppSpec::without_init("servers-ui-test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Harness {
            rt,
            _requests: requests,
        };
        h.settle();
        h
    }

    fn settle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn tree_text(&self) -> String {
        format!("{:?}", self.rt.accessibility_json())
    }

    fn has_key(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn press(&mut self, key: &str) -> bool {
        let existed = self.rt.presented(key).is_some();
        self.rt.click(key);
        self.settle();
        existed
    }

    fn send_key(&mut self, ev: KeyEvent) {
        self.rt.key(ev);
        self.settle();
    }
}

fn cmd_digit(c: char, shift: bool, alt: bool) -> KeyEvent {
    KeyEvent {
        key: Key::Command(c),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            shift,
            alt,
            logo: cfg!(target_os = "macos"),
        },
    }
}

#[test]
fn bar_exists_wide_narrow_and_offline() {
    let wide = Harness::new("bar_wide", WIDE, |_| {});
    assert!(wide.has_key(bar::BAR_KEY));
    let wide_tree = wide.tree_text();
    assert!(wide_tree.contains("All servers · Local"), "{wide_tree}");

    let mut narrow = Harness::new("bar_narrow", NARROW, |_| {});
    narrow.press("menu");
    assert!(narrow.has_key(bar::BAR_KEY));

    let offline = Harness::new("bar_offline", WIDE, |s| {
        s.bots_loaded = false;
        s.bots_error = Some("connection refused".into());
    });
    assert!(offline.has_key(bar::BAR_KEY));
    let offline_tree = offline.tree_text();
    assert!(
        offline_tree.contains("http://127.0.0.1:4040"),
        "expected server_address() in offline screen: {offline_tree}"
    );
}

#[test]
fn menu_opens_lists_servers_with_tick_and_shortcuts() {
    let mut h = Harness::new("menu_open", WIDE, |s| {
        s.probes.insert("s2".into(), Probe::Ok);
    });
    assert!(h.press(bar::BAR_KEY));
    assert!(h.has_key(bar::MENU_KEY));
    let tree = h.tree_text();
    assert!(tree.contains("Servers"), "{tree}");
    assert!(tree.contains("Local"), "{tree}");
    assert!(tree.contains("Workstation"), "{tree}");
    assert!(tree.contains("Office Mac"), "{tree}");
    assert!(tree.contains("Add server…"), "{tree}");
    assert!(tree.contains("Manage servers…"), "{tree}");
    assert!(tree.contains(&bar::shortcut_label(1)), "{tree}");
    assert!(tree.contains(&bar::shortcut_label(2)), "{tree}");
}

#[test]
fn ctrl_2_switches_even_with_composer_focus_but_not_shift_or_dialog() {
    let mut h = Harness::new("shortcut_switch", WIDE, |s| {
        s.select("b1");
        s.composer_focused = true;
    });
    // Shift+Ctrl+2 must not switch.
    h.send_key(cmd_digit('2', true, false));
    assert_eq!(h.rt.state.active_server_id.as_deref(), Some("s1"));

    // Open a dialog: Ctrl+2 must not switch.
    h.rt.update(|s, _| s.open_manage_servers());
    h.settle();
    h.send_key(cmd_digit('2', false, false));
    assert_eq!(h.rt.state.active_server_id.as_deref(), Some("s1"));

    // Close dialog: Ctrl+2 switches even with composer focused.
    h.rt.update(|s, _| {
        s.close_manage_servers();
        s.composer_focused = true;
    });
    h.settle();
    h.rt.click("draft");
    h.settle();
    assert_eq!(h.rt.focused_key().as_deref(), Some("draft"));
    h.send_key(cmd_digit('2', false, false));
    assert_eq!(h.rt.state.active_server_id.as_deref(), Some("s2"));
}

#[test]
fn form_validation_and_token_edits_and_secret_redaction() {
    let mut h = Harness::new("form_validation", WIDE, |s| {
        s.open_add_server_form(false);
    });
    assert!(h.has_key(form::FORM_KEY));
    h.press(form::SAVE_KEY);
    let tree = h.tree_text();
    assert!(tree.contains("Name is required."), "{tree}");

    // Untouched / typed / removed token edits.
    let srv = server(
        "s2",
        "Workstation",
        "https://workstation.example",
        true,
        true,
    );
    let mut f = ServerFormState::for_edit(&srv, None, false);
    assert_eq!(f.token_edit(), TokenEdit::Keep);

    let secret = "super-secret-bearer-token-123";
    f.token.text = secret.into();
    assert_eq!(f.token_edit(), TokenEdit::Set(Token::new(secret)));
    let dbg = format!("{f:?}");
    assert!(!dbg.contains(secret), "token leaked into Debug: {dbg}");

    f.token_removed = true;
    f.token.text.clear();
    assert_eq!(f.token_edit(), TokenEdit::Clear);

    // Token must never appear in accessibility tree.
    let srv2 = srv.clone();
    h.rt.update(|s, _| {
        let mut edit = ServerFormState::for_edit(&srv2, None, false);
        edit.token.text = secret.into();
        s.servers_ui.form = Some(edit);
    });
    h.settle();
    let form_tree = h.tree_text();
    assert!(
        !form_tree.contains(secret),
        "token leaked into accessibility tree: {form_tree}"
    );
}

#[test]
fn only_usable_server_has_no_delete_button() {
    // Relay servers count as usable now, so both entries are removable when two exist.
    let both = Harness::new("both_usable_with_bin", WIDE, |s| {
        s.servers.servers = vec![
            server("s1", "Local", "http://127.0.0.1:4040", false, false),
            relay_server("s3", "Office Mac (via relay)"),
        ];
        s.open_manage_servers();
    });
    assert!(both.has_key(manage::MANAGE_KEY));
    assert!(
        both.has_key("server-delete-s1"),
        "both servers should be removable when a relay server is also present"
    );
    assert!(
        both.has_key("server-delete-s3"),
        "relay server should be removable when another server exists"
    );

    // The last remaining server still cannot be removed.
    let single = Harness::new("only_usable_no_bin", WIDE, |s| {
        s.servers.servers = vec![relay_server("s3", "Office Mac (via relay)")];
        s.open_manage_servers();
    });
    assert!(single.has_key(manage::MANAGE_KEY));
    assert!(
        !single.has_key("server-delete-s3"),
        "last remaining server must not have a delete button"
    );
}

#[test]
fn confirm_switch_shows_singular_and_plural_attachment_counts() {
    let mut h = Harness::new("confirm_switch", WIDE, |s| {
        let mut ca = ChatAttachments::default();
        ca.items.push(ComposerAttachment {
            id: "a1".into(),
            name: "photo.png".into(),
            size: 100,
            kind: AttachmentKind::Picture {
                bytes: Arc::from([]),
                mime: "image/png".into(),
                dims: [10, 10],
            },
            phase: UploadPhase::Ready,
            progress: 0.0,
            stored: None,
            upload_id: None,
        });
        s.attachments.insert("s1".into(), ca);
        s.connect_to("s2");
    });
    let tree = h.tree_text();
    assert!(tree.contains("Switch server?"), "{tree}");
    assert!(
        tree.contains("1 attachment that hasn't been sent will be removed."),
        "{tree}"
    );

    h.rt.update(|s, _| {
        s.confirm_switch = Some(("s2".into(), 3));
    });
    h.settle();
    let tree2 = h.tree_text();
    assert!(
        tree2.contains("3 attachments that haven't been sent will be removed."),
        "{tree2}"
    );

    // Cancel clears it.
    assert!(h.press("confirm-switch-dialog-cancel"));
    assert!(h.rt.state.confirm_switch.is_none());
}

#[test]
fn auth_notice_rejected_and_throttled_and_hides_connection_lost() {
    let mut h = Harness::new("auth_notice", WIDE, |s| {
        s.select("b1");
        s.lost = true;
        s.auth = AuthState::TokenRejected;
    });
    let tree = h.tree_text();
    assert!(tree.contains(TOKEN_REJECTED_MESSAGE), "{tree}");
    assert!(tree.contains("Update token"), "{tree}");
    assert!(
        !tree.contains("Connection lost, retrying"),
        "sidebar must hide Connection lost while auth != Ok: {tree}"
    );

    h.rt.update(|s, _| {
        s.auth = AuthState::Throttled {
            until_ms: now_ms() + 125_000,
        };
    });
    h.settle();
    let tree_t = h.tree_text();
    assert!(tree_t.contains("Too many failed attempts"), "{tree_t}");
    assert!(!tree_t.contains("Update token"), "{tree_t}");
    assert!(h.rt.state.has_running_clock());
}

#[test]
fn token_not_remembered_error_opens_edit_form() {
    let mut h = Harness::new("token_not_remembered", WIDE, |s| {
        s.servers.servers.push(server(
            "s4",
            "Remote",
            "https://remote.example",
            true,
            false,
        ));
        s.connect_to("s4");
    });
    h.settle();
    assert!(h.has_key(form::FORM_KEY));
    let tree = h.tree_text();
    assert!(tree.contains(TOKEN_NOT_REMEMBERED), "{tree}");
}

#[test]
fn bar_pulsing_dot_has_no_layer_effects() {
    let mut h = Harness::new("bar_no_layer_effects", WIDE, |s| {
        s.online = false; // Connecting -> pulsing warn dot
    });
    h.settle();
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "pulsing bar dot must not introduce layer effects in chunks"
    );
}

#[test]
fn a_refused_form_leaves_no_toast_behind() {
    let (tx, _requests) = std::sync::mpsc::channel();
    let mut s = State::new("test".to_owned(), tx);
    s.open_add_server_form(false);
    let draft = s.servers_ui.form.as_ref().unwrap().to_draft();
    assert!(matches!(
        s.add_server(draft),
        mahcode_app::ui::AddServerOutcome::Invalid(_)
    ));
    // As long as the form is open, the message stays with it.
    assert!(!s.sync_server_error());
    assert!(s.toast.is_none());
}

#[test]
fn a_missing_token_opens_the_form_from_the_list_too() {
    let (tx, _requests) = std::sync::mpsc::channel();
    let mut s = State::new("test".to_owned(), tx);
    s.open_manage_servers();
    s.server_error = Some(("local".into(), "Could not reach host.".into()));
    assert!(!s.sync_server_error());
    assert!(s.servers_ui.form.is_none());
    s.server_error = Some(("local".into(), TOKEN_NOT_REMEMBERED.to_owned()));
    assert!(s.sync_server_error());
    let form = s.servers_ui.form.as_ref().expect("form");
    assert!(form.from_manage && form.notice.is_some());
}

#[test]
fn the_notice_leaves_the_message_box_in_the_window() {
    let h = Harness::new("notice_fits", WIDE, |s| {
        s.select("b1");
        s.auth = AuthState::TokenRejected;
    });
    let r = h.rt.presented("composer-box").expect("composer").0;
    assert!(h.rt.presented("auth-notice").is_some());
    assert!(r[1] + r[3] <= WIDE.1 + 0.5, "composer {r:?}");
}

#[test]
fn enter_in_a_form_field_saves() {
    let mut h = Harness::new("form-enter", (1200.0, 800.0), |s| {
        s.open_add_server_form(false)
    });
    assert!(!h.tree_text().contains("Name is required."));
    h.rt.click(form::NAME_KEY);
    h.send_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.settle();
    assert!(
        h.tree_text().contains("Name is required."),
        "{}",
        h.tree_text()
    );
}
