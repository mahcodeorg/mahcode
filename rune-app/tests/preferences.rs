//! Bot preferences tests in Rune's headless runtime with real pointer and keyboard events.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::overview::api;
use mahcode_app::model::overview::worker::{Command as OvCommand, Message};
use mahcode_app::model::settings::types::{Command as PrefCommand, Refusal, Reply as PrefReply};
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (360.0, 800.0);

fn fixtures(name: &str, personal: bool) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    let bot = if personal {
        json!({
            "id": "b1", "session_id": "s1", "name": "Gardener", "icon": "avatar:201",
            "status": "idle", "kind": "personal", "folder": "/tmp/fake-gardener",
            "folder_created": true, "auto_compact_tokens": null, "keep_recent_turns": 3
        })
    } else {
        json!({
            "id": "b1", "session_id": "s1", "name": "Builder", "icon": "avatar:202",
            "status": "idle", "kind": "project", "telegram_enabled": false,
            "auto_compact_tokens": 300000, "keep_recent_turns": 3
        })
    };
    write("bots.json", json!([bot]));
    write("m_s1.json", json!([]));
    write("sessions.json", json!([]));
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    ov_rx: Receiver<OvCommand>,
    pref_rx: Receiver<PrefCommand>,
    source: Source,
    pref_cmds: Vec<PrefCommand>,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), personal: bool) -> Harness {
        let source = fixtures(name, personal);
        let (send, requests) = mpsc::channel();
        let (ov_tx, ov_rx) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect(ov_tx);
        state.preferences.connect(pref_tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let spec = AppSpec::without_init("test", size, ui::view);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Harness {
            rt,
            requests,
            ov_rx,
            pref_rx,
            source,
            pref_cmds: Vec::new(),
        };
        h.serve();
        h.click("bot-b1");
        h
    }

    fn settle(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..3 {
            self.settle();
            for req in self.requests.try_iter().collect::<Vec<_>>() {
                if let Some(reply) = loader::fetch(&self.source, req) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
            for cmd in self.ov_rx.try_iter().collect::<Vec<_>>() {
                if let OvCommand::Fetch(want) = cmd {
                    let res = api::fetch(&self.source, &want);
                    self.rt
                        .update(|state, _| state.apply_overview(Message::Fetched(want, res)));
                }
            }
            for cmd in self.pref_rx.try_iter().collect::<Vec<_>>() {
                self.pref_cmds.push(cmd);
            }
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.serve();
    }
}

#[test]
fn gear_button_opens_dialog_clean_and_save_disabled() {
    let mut h = Harness::new("prefs_clean_open", WIDE, true);
    h.click("overview-settings");
    assert!(h.rt.state.preferences.open);
    let draft = h.rt.state.preferences.draft.as_ref().unwrap();
    assert!(!draft.is_dirty(), "clean bot must not start dirty");
    assert!(!draft.can_save());
    h.pref_cmds.clear();
    h.click("prefs-save");
    assert!(
        !h.pref_cmds
            .iter()
            .any(|c| matches!(c, PrefCommand::PatchBot { .. }))
    );
}

#[test]
fn picking_avatar_sends_minimal_patch_and_error_keeps_draft() {
    let mut h = Harness::new("prefs_avatar_save", WIDE, true);
    h.click("overview-settings");
    h.click("prefs-nav-0-1"); // Avatar page
    h.click("prefs-avatar-avatar:205");
    h.pref_cmds.clear();
    h.click("prefs-save");

    let patch = h.pref_cmds.iter().find_map(|c| match c {
        PrefCommand::PatchBot { patch, .. } => Some(patch.clone()),
        _ => None,
    });
    assert_eq!(patch, Some(json!({ "icon": "avatar:205" })));

    h.rt.update(|state, _| {
        state.apply_preferences(PrefReply::BotPatched {
            bot_id: "b1".into(),
            result: Err(Refusal {
                status: 500,
                code: None,
                message: "Database locked".into(),
            }),
        });
    });
    h.settle();
    assert!(h.rt.state.preferences.open);
    assert_eq!(
        h.rt.state.preferences.error.as_deref(),
        Some("Database locked")
    );
    assert_eq!(
        h.rt.state.preferences.draft.as_ref().unwrap().icon,
        "avatar:205"
    );
}

#[test]
fn delete_confirmation_includes_folder_choice_for_personal_bot() {
    let mut h = Harness::new("prefs_delete_confirm", WIDE, true);
    h.click("overview-settings");
    for _ in 0..12 {
        h.rt.wheel(700.0, 400.0, -240.0);
    }
    h.settle();
    h.click("prefs-delete-open");
    assert!(h.rt.state.preferences.confirm_delete);
    for _ in 0..6 {
        h.rt.wheel(700.0, 400.0, -240.0);
    }
    h.settle();
    h.click("prefs-delete-folder");
    assert!(h.rt.state.preferences.delete_folder);
    h.pref_cmds.clear();
    h.click("prefs-delete-confirm");
    assert!(h.pref_cmds.iter().any(|c| matches!(
        c,
        PrefCommand::DeleteBot {
            bot_id,
            delete_folder: true,
        } if bot_id == "b1"
    )));
}

#[test]
fn phone_switches_between_page_list_and_chosen_page() {
    let mut h = Harness::new("prefs_phone_nav", PHONE, true);
    h.click("overview-toggle");
    h.click("overview-settings");
    assert!(h.rt.state.preferences.open);
    assert!(!h.rt.state.preferences.phone_menu);

    h.click("prefs-phone-back");
    assert!(h.rt.state.preferences.phone_menu);

    h.click("prefs-nav-0-2"); // Utility model
    assert!(!h.rt.state.preferences.phone_menu);
    assert_eq!(
        h.rt.state.preferences.page,
        mahcode_app::model::settings::SettingsPage::Utility
    );
}

#[test]
fn switch_and_checkbox_toggle_by_click() {
    let mut h = Harness::new("prefs_switch_click", WIDE, true);
    h.click("overview-settings");
    let before =
        h.rt.state
            .preferences
            .draft
            .as_ref()
            .unwrap()
            .context_enabled;
    h.click("prefs-keep-context");
    let after =
        h.rt.state
            .preferences
            .draft
            .as_ref()
            .unwrap()
            .context_enabled;
    assert_ne!(before, after);

    h.pref_cmds.clear();
    h.click("prefs-private-switch");
    assert!(h.pref_cmds.iter().any(|c| matches!(
        c,
        PrefCommand::SetPrivate {
            bot_id,
            is_private: true,
            ..
        } if bot_id == "b1"
    )));
}
