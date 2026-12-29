//! Model stats in the Rune model picker and Settings > Models & providers.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::model_stats::{
    KeySource, ModelStatEntry, ModelStatsResponse, RefreshInterval, match_call_count,
};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::types::{Bot, Model, Page};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Runtime};

fn model(id: &str, name: &str, efforts: &[&str]) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        provider: id.split('/').next().unwrap_or_default().into(),
        reasoning_efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
        ..Model::default()
    }
}

fn sample_stats(enabled: bool) -> ModelStatsResponse {
    ModelStatsResponse {
        enabled,
        key_source: if enabled {
            KeySource::Settings
        } else {
            KeySource::None
        },
        has_settings_key: enabled,
        has_global_key: false,
        tier: Some("free".into()),
        fetched_at: Some(chrono::Utc::now().to_rfc3339()),
        next_refresh_at: None,
        refresh_interval: RefreshInterval::SixHours,
        last_error: None,
        models: if enabled {
            vec![
                ModelStatEntry {
                    slug: "claude-opus-4-6".into(),
                    name: "Claude Opus 4.6".into(),
                    creator: Some("Anthropic".into()),
                    intelligence_index: Some(54.2),
                    coding_index: Some(51.0),
                    agentic_index: Some(49.5),
                    output_tokens_per_second: Some(72.0),
                    ttft_seconds: Some(0.45),
                    price_in: Some(15.0),
                    price_out: Some(75.0),
                    release_date: Some("2026-02-01".into()),
                },
                ModelStatEntry {
                    slug: "gpt-5-mini".into(),
                    name: "GPT-5 Mini".into(),
                    creator: Some("OpenAI".into()),
                    intelligence_index: Some(41.0),
                    coding_index: None,
                    agentic_index: None,
                    output_tokens_per_second: None,
                    ttft_seconds: None,
                    price_in: Some(0.25),
                    price_out: Some(2.0),
                    release_date: None,
                },
            ]
        } else {
            Vec::new()
        },
    }
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
}

fn height_of(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect[3]
}

fn dump_text(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text.or(e.label))
        .collect::<Vec<_>>()
        .join("\n")
}

fn runtime_with_stats(stats: Option<ModelStatsResponse>) -> Runtime<State> {
    let (send, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), send);
    state.apply(Reply::Bots(Ok(vec![Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        status: "idle".into(),
        selected_model: Some("anthropic/claude-opus-4.6".into()),
        ..Bot::default()
    }])));
    state.apply(Reply::Models(Ok(vec![
        model(
            "anthropic/claude-opus-4.6",
            "Claude Opus 4.6",
            &["medium", "high"],
        ),
        model("openai/gpt-5-mini", "GPT-5 Mini", &[]),
    ])));
    state.apply(Reply::Favorites(Ok(Vec::new())));
    state.live(Incoming::Up);
    state.select("b1");
    state.apply(Reply::Messages {
        session_id: "s1".into(),
        before: None,
        page: Ok(Page::default()),
    });
    if let Some(st) = stats {
        state.apply(Reply::ModelStats(Ok(st)));
    }
    let size = (1100.0, 820.0);
    let spec = AppSpec::without_init("test", size, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

#[test]
fn picker_shows_nothing_when_disabled_and_reserves_detail_when_enabled() {
    let mut disabled = runtime_with_stats(Some(sample_stats(false)));
    disabled.click("model");
    settle(&mut disabled);
    assert!(disabled.find("picker").is_some());
    assert!(disabled.find("picker-model-stats").is_none());

    let mut enabled = runtime_with_stats(Some(sample_stats(true)));
    let calls_before_redraw = match_call_count();
    enabled.click("model");
    settle(&mut enabled);
    let strip_h_1 = height_of(&enabled, "picker-model-stats");
    let picker_h_1 = height_of(&enabled, "picker");
    let text_1 = dump_text(&enabled);
    assert!(text_1.contains("II 54.2"));
    assert!(text_1.contains("Data: Artificial Analysis"));
    assert!(text_1.contains("Coding 51"));

    // Moving to another provider's model updates the detail strip without resizing
    // and without re-running the slug matcher on redraws.
    enabled.click("provider:openai");
    settle(&mut enabled);
    let text_2 = dump_text(&enabled);
    assert!(text_2.contains("II 41"));
    assert_eq!(match_call_count(), calls_before_redraw);
    let strip_h_2 = height_of(&enabled, "picker-model-stats");
    let picker_h_2 = height_of(&enabled, "picker");
    assert_eq!(strip_h_1, strip_h_2);
    assert_eq!(picker_h_1, picker_h_2);
}

#[test]
fn settings_model_stats_loads_and_shows_controls() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".tmp/test-model-stats");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(
        dir.join("model_stats.json"),
        serde_json::to_string(&sample_stats(true)).unwrap(),
    )
    .unwrap();

    let (send, rx) = mpsc::channel::<Request>();
    let mut state = State::new("test".into(), send);
    state.apply(Reply::Bots(Ok(Vec::new())));
    let size = (1100.0, 820.0);
    let spec = AppSpec::without_init("test", size, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    rt.click("sidebar-settings");
    settle(&mut rt);
    rt.click("app-settings-nav-1-0");
    settle(&mut rt);
    assert_eq!(rt.state.app_settings.section, SettingsSection::Models);

    let source = Source::Fixtures(dir.clone());
    loader::serve_pending(&mut rt.state, &rx, &source);
    rt.click("app-settings-nav-1-0");
    settle(&mut rt);

    let txt = dump_text(&rt);
    assert!(
        txt.to_ascii_lowercase().contains("model stats"),
        "txt was: {txt}"
    );
    assert!(
        txt.contains("Key saved on daemon"),
        "data={:?} err={:?} txt={txt}",
        rt.state.app_settings.model_stats.data,
        rt.state.app_settings.model_stats.error
    );
    assert!(txt.contains("Every 6 hours"), "txt was: {txt}");
    assert!(rt.find("app-settings-model-stats-remove-key").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}
