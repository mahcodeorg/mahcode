//! Tests for the Quota settings page: usage panel prefs, weekly quota warm-up,
//! loading/error/saving states, revert on failed save, and fake server roundtrips.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::settings::quota::{
    is_selectable_warmup_model, is_warmup_dirty, move_provider, normalize_order,
    resolve_settings_providers, set_mode, toggle_hidden,
};
use mahcode_app::model::settings::types::{QuotaWarmupSettings, StampedCommand, UsageProviderItem};
use mahcode_app::model::sidebar::types::{UsageMode, UsagePrefs};
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bots.json"),
        json!([{
            "id": "b1",
            "session_id": "s1",
            "name": "Builder",
            "icon": "avatar:202",
            "status": "idle",
            "kind": "project"
        }])
        .to_string(),
    )
    .unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
    std::fs::write(
        dir.join("usage.json"),
        json!({
            "providers": [
                { "id": "claude", "label": "Claude", "status": "ok" },
                { "id": "codex", "label": "Codex", "status": "ok" },
                { "id": "antigravity", "label": "Antigravity", "status": "ok" }
            ]
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("quota-warmup.json"),
        json!({ "enabled": true, "model": "antigravity/gemini-4-neon-medium" }).to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("ui-state.json"),
        json!({
            "revision": 1,
            "prefs": {
                "usage": {
                    "mode": "used",
                    "hidden": [],
                    "order": ["claude", "codex", "antigravity", "opencode-go"]
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    pref_rx: Receiver<StampedCommand>,
    source: Source,
}

impl Harness {
    fn new(source: Source, size: (f32, f32), dark: bool) -> Self {
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(dark, 1.0));
        let mut h = Self {
            rt,
            requests,
            pref_rx,
            source,
        };
        h.serve();
        h
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..3 {
            self.settle();
            let _ = self.requests.try_iter().count();
            let pref_rx = &self.pref_rx;
            let source = &self.source;
            self.rt.update(|state, _| {
                preferences::serve_pending(state, pref_rx, source);
            });
        }
        self.settle();
    }

    fn has(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }
}

fn spawn_fake_server(
    responses: Vec<(&'static str, u16, String)>,
) -> (String, thread::JoinHandle<Vec<(String, String)>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        for (expected_prefix, status, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let first_line = req.lines().next().unwrap_or("").to_owned();
            let req_body = req.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
            assert!(
                first_line.starts_with(expected_prefix),
                "expected {expected_prefix}, got {first_line}"
            );
            seen.push((first_line, req_body));
            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
        seen
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn quota_helpers_match_web_behavior() {
    let order = normalize_order(&["codex".into(), "unknown".into(), "codex".into()]);
    assert_eq!(order, vec!["codex", "claude", "antigravity", "opencode-go"]);

    let prefs = UsagePrefs::default();
    let moved = move_provider(&prefs, "codex", -1);
    assert_eq!(moved.order[0], "codex");
    assert_eq!(moved.order[1], "claude");

    let hidden = toggle_hidden(&prefs, "claude");
    assert_eq!(hidden.hidden, vec!["claude"]);
    let unhidden = toggle_hidden(&hidden, "claude");
    assert!(unhidden.hidden.is_empty());

    let left = set_mode(&prefs, UsageMode::Left);
    assert_eq!(left.mode, UsageMode::Left);

    let resolved = resolve_settings_providers(
        &prefs.order,
        &[UsageProviderItem {
            id: "claude".into(),
            label: "Claude".into(),
            status: "ok".into(),
            ..Default::default()
        }],
    );
    assert_eq!(resolved.len(), 4);
    assert_eq!(resolved[0].status, "ok");
    assert_eq!(resolved[3].id, "opencode-go");
    assert_eq!(resolved[3].label, "OpenCode Go");
    assert_eq!(resolved[3].status, "not_configured");

    assert!(is_selectable_warmup_model(
        "antigravity/gemini-4-neon-medium"
    ));
    assert!(is_selectable_warmup_model("agy/claude-sonnet"));
    assert!(!is_selectable_warmup_model("antigravity/default"));
    assert!(!is_selectable_warmup_model("openai/gpt-5"));

    let saved = QuotaWarmupSettings {
        enabled: false,
        model: None,
    };
    let draft = QuotaWarmupSettings {
        enabled: false,
        model: Some("   ".into()),
    };
    assert!(!is_warmup_dirty(&saved, &draft));
}

#[test]
fn quota_page_renders_loading_loaded_and_error_states() {
    let mut h = Harness::new(fixtures("quota_states"), WIDE, true);
    h.rt.update(|state, _| {
        state.open_app_settings(Some(SettingsSection::Quota));
    });
    h.settle();
    assert!(h.has("app-settings-quota-loading"));

    h.serve();
    assert!(h.has("app-settings-quota-usage"));
    assert!(h.has("app-settings-usage-mode-0"));
    assert!(h.has("app-settings-usage-provider-opencode-go"));
    assert!(h.has("app-settings-quota-warmup"));
    assert!(h.has("app-settings-quota-warmup-enabled"));
    assert!(h.has("app-settings-quota-warmup-model-btn"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    // Error state shows "Try again"
    h.rt.update(|state, _| {
        state.app_settings.warmup_error = Some("daemon offline".into());
    });
    h.settle();
    assert!(h.has("app-settings-quota-warmup-error"));
    assert!(h.has("app-settings-quota-warmup-retry"));
}

#[test]
fn quota_page_renders_phone_light_and_dark() {
    for dark in [true, false] {
        let mut h = Harness::new(fixtures(&format!("quota_phone_{dark}")), PHONE, dark);
        h.rt.update(|state, _| {
            state.open_app_settings(Some(SettingsSection::Quota));
        });
        h.serve();
        assert!(h.has("app-settings-quota-usage"));
        assert!(h.has("app-settings-quota-warmup"));
        assert!(!h.rt.has_layer_effects_in_chunks());
    }
}

#[test]
fn quota_failed_saves_revert_to_last_known_server_value_and_keep_error() {
    let (base, handle) = spawn_fake_server(vec![
        (
            "PUT /api/ui-state",
            500,
            json!({"error": "internal", "message": "ui-state write failed"}).to_string(),
        ),
        (
            "PUT /api/antigravity/quota-warmup",
            500,
            json!({"error": "internal", "message": "warmup write failed"}).to_string(),
        ),
    ]);
    let client = mahcode_app::model::api::Client::new(&base);
    let source = Source::Daemon(client);
    let (send, _requests) = mpsc::channel();
    let (pref_tx, pref_rx) = mpsc::channel();
    let mut state = State::new("test".to_owned(), send);
    state.preferences.connect(pref_tx);
    state.sidebar.store.ui_state_loaded = true;
    state.sidebar.store.ui_state.prefs.usage.mode = UsageMode::Used;
    state.app_settings.ui_state_saved_usage =
        Some(state.sidebar.store.ui_state.prefs.usage.clone());
    state.app_settings.warmup_loaded = true;
    state.app_settings.warmup_saved = QuotaWarmupSettings {
        enabled: false,
        model: None,
    };
    state.app_settings.warmup_draft = state.app_settings.warmup_saved.clone();

    state.set_usage_mode(UsageMode::Left);
    assert_eq!(
        state.sidebar.store.ui_state.prefs.usage.mode,
        UsageMode::Left
    );
    preferences::serve_pending(&mut state, &pref_rx, &source);
    assert_eq!(
        state.sidebar.store.ui_state.prefs.usage.mode,
        UsageMode::Used
    );
    assert_eq!(
        state.app_settings.ui_state_error.as_deref(),
        Some("ui-state write failed")
    );

    state.toggle_warmup_enabled();
    assert!(state.app_settings.warmup_draft.enabled);
    state.save_quota_warmup();
    preferences::serve_pending(&mut state, &pref_rx, &source);
    assert!(
        state.app_settings.warmup_draft.enabled,
        "failed warm-up save must keep the user's draft choice"
    );
    assert_eq!(
        state.app_settings.warmup_error.as_deref(),
        Some("warmup write failed")
    );
    assert!(!state.app_settings.warmup_saving);

    // Save can be pressed again with the preserved draft.
    state.save_quota_warmup();
    assert!(state.app_settings.warmup_saving);

    let seen = handle.join().unwrap();
    assert_eq!(seen.len(), 2);
}

#[test]
fn quota_renders_provider_marks_for_all_providers() {
    let mut h = Harness::new(fixtures("quota_marks"), WIDE, true);
    h.rt.update(|state, _| {
        state.open_app_settings(Some(SettingsSection::Quota));
    });
    h.serve();
    for id in ["claude", "codex", "antigravity", "opencode-go"] {
        assert!(
            h.has(&format!("app-settings-usage-mark-{id}")),
            "missing provider mark for {id}"
        );
    }
    assert!(!h.rt.has_layer_effects_in_chunks());
}
