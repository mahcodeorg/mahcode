//! Headless Runtime tests for the calm overview context bar.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::sidebar::model_info::{GaugeLevel, gauge_level};
use mahcode_app::model::source::Source;
use mahcode_app::ui::kit::Theme;
use mahcode_app::ui::{self, State, overview};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

fn open_with_context(name: &str, used: u64, threshold: u64, status: &str) -> Runtime<State> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1",
            "session_id": "s1",
            "name": "Builder",
            "description": "Writes code",
            "icon": "avatar:201",
            "status": status,
            "context_tokens": used,
            "auto_compact_tokens": threshold
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let (cmd_tx, commands) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.overview.connect(cmd_tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    overview::serve_pending(&mut state, &commands, &source);
    let mut spec = AppSpec::without_init("context_bar", (1400.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1400.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt
}

#[test]
fn running_bot_context_bar_has_no_looping_element() {
    let mut rt = open_with_context("ctx_bar_running", 50_000, 100_000, "running");
    assert!(
        rt.presented("context-fill").is_some(),
        "expected context-fill bar element"
    );
    // Let any one-shot transitions settle; the bar itself must not keep animating.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let reasons = format!("{:?}", rt.animating_reasons());
    assert!(
        !reasons.contains("context-fill") && !reasons.contains("sweep"),
        "context bar should not loop while bot runs: {reasons}"
    );
}

#[test]
fn context_bar_color_follows_gauge_level_thresholds() {
    for dark in [true, false] {
        let theme = Theme::new(dark);
        assert_eq!(gauge_level(0.5), GaugeLevel::Ok);
        assert_eq!(gauge_level(0.75), GaugeLevel::Warn);
        assert_eq!(gauge_level(0.95), GaugeLevel::Danger);
        assert_eq!(
            overview::context_bar_color(&theme, 0.5),
            theme.accent
        );
        assert_eq!(
            overview::context_bar_color(&theme, 0.75),
            theme.warn
        );
        assert_eq!(
            overview::context_bar_color(&theme, 0.95),
            theme.danger
        );
    }
}
