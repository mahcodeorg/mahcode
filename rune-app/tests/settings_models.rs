//! Tests for the Models & providers settings page, search/grouping, loading/error/empty states,
//! and secret-redaction guarantees.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::settings::quota::{filter_models, group_models_by_provider};
use mahcode_app::model::settings::types::{ModelCatalogItem, StampedCommand};
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(name: &str, models_json: serde_json::Value) -> Source {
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
    std::fs::write(dir.join("models.json"), models_json.to_string()).unwrap();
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

#[test]
fn models_grouping_and_filtering_match_web() {
    let items = vec![
        ModelCatalogItem {
            id: "openai/gpt-5.2".into(),
            provider: "openai".into(),
            name: "GPT-5.2".into(),
            status: "configured".into(),
            is_active: false,
            context_window_tokens: Some(400_000),
            reasoning: true,
        },
        ModelCatalogItem {
            id: "anthropic/claude-sonnet-4-6".into(),
            provider: "anthropic".into(),
            name: "Claude Sonnet 4.6".into(),
            status: "configured".into(),
            is_active: true,
            context_window_tokens: Some(200_000),
            reasoning: true,
        },
        ModelCatalogItem {
            id: "anthropic/claude-haiku-4-5".into(),
            provider: "anthropic".into(),
            name: "Claude Haiku 4.5".into(),
            status: "discovered".into(),
            is_active: false,
            context_window_tokens: Some(200_000),
            reasoning: false,
        },
    ];
    let filtered = filter_models(&items, "claude");
    assert_eq!(filtered.len(), 2);
    let groups = group_models_by_provider(&filtered);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].provider, "anthropic");
    assert_eq!(groups[0].configured, 1);
    assert_eq!(groups[0].models[0].name, "Claude Haiku 4.5");
    assert_eq!(groups[0].models[1].name, "Claude Sonnet 4.6");
}

#[test]
fn models_page_renders_loading_loaded_empty_and_error() {
    let sample = json!([
        {
            "id": "anthropic/claude-sonnet-4-6",
            "provider": "anthropic",
            "name": "Claude Sonnet 4.6",
            "status": "configured",
            "isActive": true,
            "contextWindowTokens": 200000,
            "reasoning": true
        }
    ]);
    let mut h = Harness::new(fixtures("models_loaded", sample), WIDE, true);
    h.rt.update(|state, _| {
        state.open_app_settings(Some(SettingsSection::Models));
    });
    h.settle();
    assert!(h.has("app-settings-models-loading"));

    h.serve();
    assert!(h.has("app-settings-models-search"));
    assert!(h.has("app-settings-models-group-anthropic"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    // Filter with no match
    h.rt.update(|state, _| {
        state.app_settings.models_query.text = "nonexistent-xyz".into();
    });
    h.settle();
    assert!(h.has("app-settings-models-empty"));

    // Error state with Try again
    h.rt.update(|state, _| {
        state.app_settings.models_error = Some("failed to fetch models".into());
    });
    h.settle();
    assert!(h.has("app-settings-models-error"));
    assert!(h.has("app-settings-models-retry"));

    // Empty catalog from daemon
    let mut empty_h = Harness::new(fixtures("models_empty", json!([])), PHONE, false);
    empty_h.rt.update(|state, _| {
        state.open_app_settings(Some(SettingsSection::Models));
    });
    empty_h.serve();
    assert!(empty_h.has("app-settings-models-empty"));
}

#[test]
fn app_settings_debug_redacts_text_inputs() {
    let source = fixtures("models_debug", json!([]));
    let (send, _requests) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.app_settings.filter.text = "secret-token-should-not-appear".into();
    state.app_settings.models_query.text = "sk-live-secret-12345".into();
    let dbg = format!("{:?}", state.app_settings);
    assert!(!dbg.contains("secret-token-should-not-appear"));
    assert!(!dbg.contains("sk-live-secret-12345"));
}

#[test]
fn models_list_virtualizes_large_catalog_to_visible_rows_and_caches_grouping() {
    let items: Vec<serde_json::Value> = (0..600)
        .map(|i| {
            let provider = match i % 4 {
                0 => "anthropic",
                1 => "openai",
                2 => "google",
                _ => "antigravity",
            };
            json!({
                "id": format!("{provider}/model-{i:03}"),
                "provider": provider,
                "name": format!("Model {i:03}"),
                "status": "configured",
                "isActive": i == 0,
                "contextWindowTokens": 200_000,
                "reasoning": i % 2 == 0
            })
        })
        .collect();
    let mut h = Harness::new(fixtures("models_virtual_600", json!(items)), WIDE, true);
    h.rt.update(|state, _| {
        state.open_app_settings(Some(SettingsSection::Models));
    });
    h.serve();

    assert!(h.has("app-settings-models-list"));
    let built_rows = (0..600)
        .filter(|i| h.has(&format!("app-settings-models-row-{i}")))
        .count();
    assert!(
        built_rows > 0 && built_rows <= 40,
        "expected only a screenful of virtual rows to be built, got {built_rows}"
    );
    assert!(!h.has("app-settings-models-row-550"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    let ver_before = h.rt.state.app_settings.models_cache.borrow().version;
    h.settle();
    let ver_after = h.rt.state.app_settings.models_cache.borrow().version;
    assert_eq!(
        ver_before, ver_after,
        "redraws without catalog or query changes must reuse cached groups"
    );
}
