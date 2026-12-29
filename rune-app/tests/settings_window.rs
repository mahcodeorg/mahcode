//! Global Settings window tests in Rune's headless runtime with real pointer and IME events.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::app_prefs::{SettingsSection, ThemePref};
use mahcode_app::model::source::Source;
use mahcode_app::model::store::Saved;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (400.0, 800.0);

fn fixtures(name: &str, health: Option<serde_json::Value>) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1",
        "session_id": "s1",
        "name": "Builder",
        "icon": "avatar:202",
        "status": "idle",
        "kind": "project",
        "auto_compact_tokens": 300000,
        "keep_recent_turns": 3
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
    if let Some(h) = health {
        std::fs::write(dir.join("health.json"), h.to_string()).unwrap();
    }
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
    saved: Vec<Saved>,
}

impl Harness {
    fn new(
        name: &str,
        size: (f32, f32),
        health: Option<serde_json::Value>,
        persists: bool,
    ) -> Self {
        let source = fixtures(name, health);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.persists = persists;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let spec = AppSpec::without_init("test", size, ui::view);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            requests,
            source,
            saved: Vec::new(),
        };
        h.serve();
        h
    }

    fn settle(&mut self) {
        for _ in 0..10 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..3 {
            self.settle();
            for req in self.requests.try_iter().collect::<Vec<_>>() {
                if let Request::Save(doc) = req {
                    self.saved.push(doc);
                    continue;
                }
                if let Some(reply) = loader::fetch(&self.source, req) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.serve();
    }

    fn type_text(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.into()));
        self.settle();
    }

    fn dump_text(&self) -> String {
        self.rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text.or(e.label))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[test]
fn gear_button_opens_global_settings() {
    let mut h = Harness::new("settings_open_gear", WIDE, None, false);
    assert!(!h.rt.state.app_settings.open);
    h.click("sidebar-settings");
    assert!(h.rt.state.app_settings.open);
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::General);
    assert!(h.rt.find("app-settings").is_some());
    assert!(h.rt.find("app-settings-page-General").is_some());
    assert!(
        h.dump_text()
            .contains("Enter sends, Shift+Enter adds a line.")
    );

    h.click("app-settings-close");
    assert!(!h.rt.state.app_settings.open);
}

#[test]
fn navigation_between_pages_and_placeholders() {
    let mut h = Harness::new("settings_nav_pages", WIDE, None, false);
    h.click("sidebar-settings");

    // Appearance (group 0, item 1)
    h.click("app-settings-nav-0-1");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Appearance);
    assert!(h.rt.find("app-settings-theme").is_some());

    // Keyboard (group 0, item 2) -> placeholder
    h.click("app-settings-nav-0-2");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Keyboard);
    assert!(h.rt.find("app-settings-placeholder").is_some());
    assert!(h.dump_text().contains("Keyboard is not yet in this app."));

    // About (group 4, item 0) — scroll nav list so it is within view
    h.rt.wheel(150.0, 300.0, -240.0);
    h.settle();
    h.click("app-settings-nav-4-0");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::About);
    assert!(h.rt.find("app-settings-page-About").is_some());
}

#[test]
fn filter_narrows_navigation_list() {
    let mut h = Harness::new("settings_filter", WIDE, None, false);
    h.click("sidebar-settings");
    assert!(h.rt.find("app-settings-nav-4-0").is_some());

    h.click("app-settings-filter");
    h.type_text("theme");
    // Only Appearance matches "theme" (via keywords), so it becomes group 0 item 0.
    assert!(h.rt.find("app-settings-nav-0-0").is_some());
    assert!(h.rt.find("app-settings-nav-0-1").is_none());
    assert!(h.rt.find("app-settings-nav-4-0").is_none());

    h.click("app-settings-nav-0-0");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Appearance);
}

#[test]
fn phone_width_layout_and_back_navigation() {
    let mut h = Harness::new("settings_phone", PHONE, None, false);
    h.click("sidebar-settings");
    assert!(h.rt.state.app_settings.open);
    assert!(!h.rt.state.app_settings.phone_menu);
    assert!(h.rt.find("app-settings-phone-back").is_some());

    h.click("app-settings-phone-back");
    assert!(h.rt.state.app_settings.phone_menu);
    assert!(h.rt.find("app-settings-nav-0-1").is_some());

    h.click("app-settings-nav-0-1");
    assert!(!h.rt.state.app_settings.phone_menu);
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Appearance);
    assert!(h.rt.find("app-settings-theme").is_some());
}

#[test]
fn theme_choice_applies_and_persists() {
    let mut h = Harness::new("settings_theme_persist", WIDE, None, true);
    h.click("sidebar-settings");
    h.click("app-settings-nav-0-1");

    // Options: 0 = System, 1 = Light, 2 = Dark
    h.click("app-settings-theme-1");
    assert_eq!(h.rt.state.app_prefs.theme, ThemePref::Light);
    assert_eq!(h.rt.state.dark, Some(false));
    let saved_light = h.saved.last().expect("Light theme should be saved").clone();
    assert_eq!(saved_light.prefs.theme, ThemePref::Light);

    h.click("app-settings-theme-2");
    assert_eq!(h.rt.state.app_prefs.theme, ThemePref::Dark);
    assert_eq!(h.rt.state.dark, Some(true));

    h.click("app-settings-theme-0");
    assert_eq!(h.rt.state.app_prefs.theme, ThemePref::System);
    assert_eq!(h.rt.state.dark, None);

    // Restoring the saved Light preference on a fresh State applies it.
    let (tx, _rx) = mpsc::channel();
    let mut fresh = State::new("http://127.0.0.1:4040".into(), tx);
    fresh.restore(saved_light);
    assert_eq!(fresh.app_prefs.theme, ThemePref::Light);
    assert_eq!(fresh.dark, Some(false));
}

#[test]
fn about_page_shows_app_and_daemon_versions() {
    let health = json!({
        "status": "ok",
        "version": "9.8.7",
        "os": "macos"
    });
    let mut h = Harness::new("settings_about", WIDE, Some(health), false);
    h.click("sidebar-settings");
    h.rt.wheel(150.0, 300.0, -240.0);
    h.settle();
    h.click("app-settings-nav-4-0");

    let dump = h.dump_text();
    assert!(dump.contains("mahcode"));
    assert!(dump.contains(env!("CARGO_PKG_VERSION")));
    assert!(dump.contains("9.8.7"));
    assert!(dump.contains(&h.source.name()));
}
