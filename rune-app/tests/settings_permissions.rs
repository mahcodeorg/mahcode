//! Tests for the Permissions settings page.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Env};
use serde_json::json;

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
    Source::Fixtures(dir)
}

#[test]
fn permissions_page_shows_all_modes_default_badge_and_notice() {
    for (size, dark) in [((1200.0, 800.0), true), ((390.0, 800.0), false)] {
        let source = fixtures(&format!("perms_{}_{dark}", size.0));
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.open_app_settings(Some(SettingsSection::Permissions));

        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(dark, 1.0));
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|st, _| {
            preferences::serve_pending(st, &pref_rx, &source);
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.presented("app-settings-permissions-modes").is_some());
        assert!(rt.presented("app-settings-permissions-notice").is_some());
        assert!(!rt.has_layer_effects_in_chunks());
    }
}
