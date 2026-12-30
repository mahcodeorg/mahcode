//! Headless Runtime tests verifying shimmer alignment in the sidebar bot sessions list and the
//! overview panel's managed sessions list when a running session title is truncated.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State, overview};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const LONG_TITLE: &str = "Investigate intermittent layout shift across sidebar sessions and overview managed session rows";

fn open_with_running_session(name: &str) -> Runtime<State> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1",
            "session_id": "s1",
            "name": "Builder",
            "description": "Writes code",
            "icon": "avatar:201",
            "status": "idle"
        }
    ]);
    let sessions = json!([
        {
            "id": "ms1",
            "title": LONG_TITLE,
            "owner_session_id": "s1",
            "status": "running",
            "updated_at": "2026-03-01T10:00:00Z",
            "last_message_at": "2026-03-01T10:00:00Z"
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), sessions.to_string()).unwrap();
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
    state.sidebar.bot_sessions_open.insert("b1".into());
    let mut spec = AppSpec::without_init("shimmer_places", (1500.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1500.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    // Serve any overview requests triggered on first frame.
    overview::serve_pending(&mut rt.state, &commands, &source);
    rt.frame(1.0 / 60.0);
    rt
}

fn tick(rt: &mut Runtime<State>, secs: f64) {
    let dt = 1.0 / 60.0;
    let steps = (secs / dt).round().max(1.0) as usize;
    for _ in 0..steps {
        rt.frame(dt);
    }
}

#[test]
fn truncated_running_session_shimmer_stays_aligned_in_sidebar_and_overview() {
    let mut rt = open_with_running_session("shimmer_sidebar_and_overview");
    let keys = ["bot-sess-ms1-title", "session-ms1-title"];

    for step in 0..5 {
        for key in keys {
            let (base_r, _) = rt
                .presented(&format!("{key}-base"))
                .unwrap_or_else(|| panic!("missing {key}-base at step {step}"));
            let (hi_r, _) = rt
                .presented(&format!("{key}-hi"))
                .unwrap_or_else(|| panic!("missing {key}-hi at step {step}"));
            assert!(
                (hi_r[0] - base_r[0]).abs() <= 0.5,
                "{key} step {step}: left edge drifted: base={base_r:?} hi={hi_r:?}"
            );
            assert!(
                (hi_r[2] - base_r[2]).abs() <= 0.5,
                "{key} step {step}: width differed: base={base_r:?} hi={hi_r:?}"
            );
            // Confirm it is actually truncated (much narrower than the 95-char string).
            assert!(
                base_r[2] < 360.0,
                "{key} step {step}: expected truncated title, got width {}",
                base_r[2]
            );
        }
        tick(&mut rt, 0.44);
    }
}

/// A running session's shimmer is on screen for hours: it must redraw only itself. Rune falls back to
/// the whole window when anything on screen draws a layer.
#[test]
fn a_running_session_never_redraws_the_whole_window() {
    let mut rt = open_with_running_session("shimmer_partial_redraw");
    tick(&mut rt, 1.0);
    for step in 0..60 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.has_layer_effects_in_chunks(),
            "step {step}: something on screen draws a layer"
        );
        let kinds: Vec<String> = rt
            .instances()
            .iter()
            .filter_map(|i| i.kind())
            .map(|k| format!("{k:?}"))
            .filter(|k| k.contains("Layer"))
            .collect();
        assert!(kinds.is_empty(), "step {step}: {kinds:?}");
    }
}
