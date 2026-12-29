//! Tests for the Automations settings page.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::app_prefs::{FontSizePref, SettingsSection};
use mahcode_app::model::settings::SettingsPage;
use mahcode_app::model::settings::types::StampedCommand;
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
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    pref_rx: Receiver<StampedCommand>,
    source: Source,
}

impl Harness {
    fn new(
        source: Source,
        size: (f32, f32),
        dark: bool,
        selected_bot: Option<&str>,
        font_size: FontSizePref,
    ) -> Self {
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.app_prefs.font_size = font_size;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        if let Some(id) = selected_bot {
            state.select(id);
        }
        state.open_app_settings(Some(SettingsSection::Automations));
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
}

#[test]
fn automations_page_renders_across_sizes_and_font_scales() {
    for (size, dark, font_size) in [
        (WIDE, true, FontSizePref::Default),
        (PHONE, false, FontSizePref::Default),
        (PHONE, true, FontSizePref::Large),
    ] {
        let source = fixtures(&format!("auto_render_{}_{dark}_{font_size:?}", size.0));
        let h = Harness::new(source, size, dark, Some("b1"), font_size);
        assert!(h.rt.presented("app-settings-automations-manage").is_some());
        assert!(h.rt.presented("app-settings-automations-open").is_some());
        assert!(!h.rt.has_layer_effects_in_chunks());
    }
}

#[test]
fn automations_button_disabled_without_selected_bot() {
    let source = fixtures("auto_no_bot");
    let mut h = Harness::new(source, WIDE, true, None, FontSizePref::Default);
    assert!(h.rt.presented("app-settings-automations-open").is_some());
    h.rt.click("app-settings-automations-open");
    h.serve();
    assert!(h.rt.state.app_settings.open);
    assert!(h.rt.state.preferences.session.is_none());
}

#[test]
fn automations_button_opens_schedules_preferences_for_selected_bot() {
    let source = fixtures("auto_open_schedules");
    let mut h = Harness::new(source, WIDE, true, Some("b1"), FontSizePref::Default);
    h.rt.click("app-settings-automations-open");
    h.serve();
    let st = &h.rt.state;
    assert!(!st.app_settings.open);
    let ses = st
        .preferences
        .session
        .as_ref()
        .expect("schedules dialog should open");
    assert_eq!(ses.bot_id, "b1");
    assert_eq!(ses.page, SettingsPage::Schedules);
}
