//! Global Settings window tests in Rune's headless runtime with real pointer and IME events.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::api::UtilityModelsPatch;
use mahcode_app::model::app_prefs::{SettingsSection, ThemePref};
use mahcode_app::model::overview::types::UtilityModels;
use mahcode_app::model::source::Source;
use mahcode_app::model::store::Saved;
use mahcode_app::ui::app_settings::UtilityArea;
use mahcode_app::ui::{self, Reply, Request, State};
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
    put_utility_patches: Vec<(UtilityArea, UtilityModelsPatch)>,
    set_concurrency: Vec<u32>,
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
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            requests,
            source,
            saved: Vec::new(),
            put_utility_patches: Vec::new(),
            set_concurrency: Vec::new(),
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
                match req {
                    Request::Save(doc) => {
                        self.saved.push(doc);
                        continue;
                    }
                    Request::PutUtilityModels { area, patch } => {
                        self.put_utility_patches.push((area, patch.clone()));
                        let mut next = self
                            .rt
                            .state
                            .app_settings
                            .utility_models
                            .clone()
                            .unwrap_or_default();
                        if let Some(g) = patch.general {
                            next.general = g;
                        }
                        if let Some(p) = patch.private {
                            next.private = p;
                        }
                        if let Some(np) = patch.new_project_bots {
                            next.new_project_bots = Some(np);
                        }
                        if let Some(np) = patch.new_personal_bots {
                            next.new_personal_bots = Some(np);
                        }
                        self.rt.update(|state, _| {
                            state.apply(Reply::UtilityModelsSaved {
                                area,
                                result: Ok(next),
                            });
                        });
                        continue;
                    }
                    Request::SetUtilityConcurrency { limit } => {
                        self.set_concurrency.push(limit);
                        self.rt.update(|state, _| {
                            state.apply(Reply::UtilityConcurrencySaved(Ok(limit)));
                        });
                        continue;
                    }
                    other => {
                        if let Some(reply) = loader::fetch(&self.source, other) {
                            self.rt.update(|state, _| state.apply(reply));
                        }
                    }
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
    h.click("rail-settings");
    assert!(h.rt.state.app_settings.open);
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::General);
    assert!(h.rt.find("app-settings").is_some());
    assert!(h.rt.find("app-settings-page-General").is_some());
    assert!(
        h.dump_text()
            .contains("Choose which key sends a message in the chat composer.")
    );

    h.click("app-settings-close");
    assert!(!h.rt.state.app_settings.open);
}

#[test]
fn navigation_between_pages_and_placeholders() {
    let mut h = Harness::new("settings_nav_pages", WIDE, None, false);
    h.click("rail-settings");

    // Appearance (group 0, item 1)
    h.click("app-settings-nav-0-1");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Appearance);
    assert!(h.rt.find("app-settings-theme").is_some());

    // Keyboard (group 0, item 2) -> real page
    h.click("app-settings-nav-0-2");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Keyboard);
    assert!(h.rt.find("app-settings-page-Keyboard").is_some());

    // Models & providers (group 1, item 0) -> real page
    h.click("app-settings-nav-1-0");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Models);
    assert!(h.rt.find("app-settings-page-Models").is_some());

    // Speech recognition (group 1, item 2) -> placeholder
    h.click("app-settings-nav-1-2");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Speech);
    assert!(h.rt.find("app-settings-placeholder").is_some());
    assert!(
        h.dump_text()
            .contains("Speech recognition is not yet in this app.")
    );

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
    h.click("rail-settings");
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
    h.click("menu");
    h.click("footer-settings");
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
    h.click("rail-settings");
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
    h.click("rail-settings");
    h.rt.wheel(150.0, 300.0, -240.0);
    h.settle();
    h.click("app-settings-nav-4-0");

    let dump = h.dump_text();
    assert!(dump.contains("mahcode"));
    assert!(dump.contains(env!("CARGO_PKG_VERSION")));
    assert!(dump.contains("9.8.7"));
    assert!(dump.contains(&h.source.name()));
}

#[test]
fn keyboard_page_lists_native_shortcuts_with_os_key_names() {
    let mut h = Harness::new("settings_keyboard", WIDE, None, false);
    h.click("rail-settings");
    h.click("app-settings-nav-0-2");

    let dump = h.dump_text();
    assert!(dump.contains("Send message"));
    assert!(dump.contains("Add a new line"));
    assert!(dump.contains("Move selection"));
    assert!(dump.contains("Providers \u{2194} models (empty search)"));
    assert!(dump.contains("Reasoning effort (empty search)"));
    assert!(dump.contains("Choose model"));
    assert!(dump.contains("Close dialog or menu"));
    if cfg!(target_os = "macos") {
        assert!(dump.contains("⇧Enter"));
        assert!(dump.contains("← / → or Tab / ⇧Tab"));
        assert!(dump.contains("⇧← / ⇧→"));
    } else {
        assert!(dump.contains("Shift+Enter"));
        assert!(dump.contains("← / → or Tab / Shift+Tab"));
        assert!(dump.contains("Shift+Left / Shift+Right"));
    }
    // Web-only workspace shortcuts must not be listed.
    assert!(!dump.contains("Command palette"));
    assert!(!dump.contains("Toggle right panel"));
}

#[test]
fn utility_models_shows_fixtures_and_saves_changes() {
    let mut h = Harness::new("settings_utility", WIDE, None, false);
    let Source::Fixtures(ref dir) = h.source else {
        unreachable!();
    };
    let models = json!([
        { "id": "openai/gpt-5-mini", "name": "GPT-5 Mini" },
        { "id": "anthropic/claude-haiku-4-5", "name": "Claude Haiku 4.5" },
        { "id": "deepseek/deepseek-chat", "name": "DeepSeek Chat" }
    ]);
    let utility = json!({
        "general": "openai/gpt-5-mini",
        "private": null,
        "general_off": false,
        "free_models": ["openai/gpt-5-mini"],
        "new_project_bots": "general",
        "new_personal_bots": "general"
    });
    std::fs::write(dir.join("models.json"), models.to_string()).unwrap();
    std::fs::write(dir.join("utility.json"), utility.to_string()).unwrap();
    std::fs::write(
        dir.join("utility_concurrency.json"),
        json!({ "limit": 4 }).to_string(),
    )
    .unwrap();

    // Reload models into State.
    h.rt.update(|state, _| state.retry());
    h.serve();

    h.click("rail-settings");
    // Utility models is group 1, item 1.
    h.click("app-settings-nav-1-1");
    assert_eq!(h.rt.state.app_settings.section, SettingsSection::Utility);

    let dump = h.dump_text();
    assert!(dump.contains("Why it matters"));
    assert!(dump.contains("GPT-5 Mini"));
    assert!(dump.contains("Private work waits: no shortening and no notes until you choose."));
    assert!(dump.contains("Parallel utility calls"));
    assert!(dump.contains("4"));

    // Pick a Private model via the model picker.
    h.click("app-settings-utility-private-btn");
    assert!(h.rt.state.app_settings.utility_picker.open);
    h.click("pick:anthropic/claude-haiku-4-5");
    assert_eq!(
        h.put_utility_patches.last(),
        Some(&(
            UtilityArea::Private,
            UtilityModelsPatch {
                private: Some(Some("anthropic/claude-haiku-4-5".into())),
                ..Default::default()
            }
        ))
    );
    assert!(h.dump_text().contains("Saved."));

    // Clear the General model.
    h.click("app-settings-utility-general-clear");
    assert_eq!(
        h.put_utility_patches.last(),
        Some(&(
            UtilityArea::General,
            UtilityModelsPatch {
                general: Some(None),
                ..Default::default()
            }
        ))
    );

    // Scroll down to Defaults & Parallel calls.
    h.rt.wheel(600.0, 400.0, -400.0);
    h.settle();

    // Switch default for new personal bots to Private.
    h.click("app-settings-utility-pers-default-1");
    assert_eq!(
        h.put_utility_patches.last(),
        Some(&(
            UtilityArea::Defaults,
            UtilityModelsPatch {
                new_personal_bots: Some("private".into()),
                ..Default::default()
            }
        ))
    );

    // Change parallel utility calls limit from 4 to 2 (index 1 in 1..=10).
    h.click("app-settings-utility-limit");
    assert!(h.rt.state.app_settings.utility_limit_open);
    h.click("app-settings-utility-limit-opt-1");
    assert_eq!(h.set_concurrency, vec![2]);
}

#[test]
fn utility_models_hides_parallel_calls_when_missing() {
    let mut h = Harness::new("settings_utility_no_limit", WIDE, None, false);
    let Source::Fixtures(ref dir) = h.source else {
        unreachable!();
    };
    let utility: UtilityModels = serde_json::from_value(json!({
        "general": null,
        "private": null,
        "general_off": true,
        "new_project_bots": "general",
        "new_personal_bots": "private"
    }))
    .unwrap();
    assert!(utility.general_off);
    std::fs::write(
        dir.join("utility.json"),
        json!({
            "general": null,
            "private": null,
            "general_off": true,
            "new_project_bots": "general",
            "new_personal_bots": "private"
        })
        .to_string(),
    )
    .unwrap();

    h.click("rail-settings");
    h.click("app-settings-nav-1-1");
    let dump = h.dump_text();
    assert!(dump.contains("Until you choose, long chats of General bots"));
    assert!(!dump.contains("Parallel utility calls"));
}

fn seed_utility(h: &mut Harness) {
    let Source::Fixtures(ref dir) = h.source else {
        unreachable!();
    };
    let models = json!([
        { "id": "openai/gpt-5-mini", "name": "GPT-5 Mini" },
        { "id": "anthropic/claude-haiku-4-5", "name": "Claude Haiku 4.5" },
        { "id": "deepseek/deepseek-chat", "name": "DeepSeek Chat" }
    ]);
    let utility = json!({
        "general": "openai/gpt-5-mini",
        "private": null,
        "general_off": false,
        "free_models": ["openai/gpt-5-mini"],
        "new_project_bots": "general",
        "new_personal_bots": "general"
    });
    std::fs::write(dir.join("models.json"), models.to_string()).unwrap();
    std::fs::write(dir.join("utility.json"), utility.to_string()).unwrap();
    std::fs::write(
        dir.join("utility_concurrency.json"),
        json!({ "limit": 4 }).to_string(),
    )
    .unwrap();
    h.rt.update(|state, _| state.retry());
    h.serve();
}

#[test]
fn utility_overlays_keep_settings_shell_steady_and_scroll_position() {
    let mut h = Harness::new("settings_utility_steady", (1500.0, 900.0), None, false);
    seed_utility(&mut h);
    h.click("rail-settings");
    h.click("app-settings-nav-1-1");
    for _ in 0..20 {
        h.rt.frame(1.0 / 60.0);
    }
    let page_before_scroll = h.rt.presented("app-settings-page-Utility").expect("page").0;
    let shell_before = h.rt.presented("app-settings").expect("shell");
    let scroll_x = page_before_scroll[0] + page_before_scroll[2] * 0.5;
    let scroll_y = page_before_scroll[1] + 200.0;
    h.rt.wheel(scroll_x, scroll_y, -120.0);
    for _ in 0..10 {
        h.rt.frame(1.0 / 60.0);
    }
    let scrolled_y = h.rt.presented("app-settings-page-Utility").expect("page").0[1];

    let check_steady = |h: &mut Harness, label: &str| {
        for f in 0..30 {
            h.rt.frame(1.0 / 60.0);
            let (rect, opacity) =
                h.rt.presented("app-settings")
                    .unwrap_or_else(|| panic!("{label} frame {f}: missing app-settings"));
            assert_eq!(
                rect, shell_before.0,
                "{label} frame {f}: shell moved/resized"
            );
            assert!(
                (opacity - 1.0).abs() < 0.001,
                "{label} frame {f}: shell opacity dipped to {opacity}"
            );
        }
        let cur_y = h.rt.presented("app-settings-page-Utility").expect("page").0[1];
        assert!(
            (cur_y - scrolled_y).abs() < 0.5,
            "{label}: scroll position shifted {scrolled_y} -> {cur_y}"
        );
    };

    // 1. Model picker open + close with Escape.
    h.rt.click("app-settings-utility-private-btn");
    check_steady(&mut h, "open model picker");
    assert!(h.rt.presented("picker").is_some(), "picker open");
    h.rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    check_steady(&mut h, "close model picker");
    assert!(h.rt.presented("picker").is_none(), "picker closed");
    assert!(h.rt.state.app_settings.open, "settings still open");

    // 2. Parallel utility calls menu open + close with Escape.
    h.rt.wheel(scroll_x, scroll_y, -400.0);
    for _ in 0..10 {
        h.rt.frame(1.0 / 60.0);
    }
    let scrolled_y = h.rt.presented("app-settings-page-Utility").expect("page").0[1];
    h.rt.click("app-settings-utility-limit");
    for f in 0..30 {
        h.rt.frame(1.0 / 60.0);
        let (rect, opacity) =
            h.rt.presented("app-settings")
                .unwrap_or_else(|| panic!("open limit menu frame {f}: missing app-settings"));
        assert_eq!(
            rect, shell_before.0,
            "open limit menu frame {f}: shell moved/resized"
        );
        assert!(
            (opacity - 1.0).abs() < 0.001,
            "open limit menu frame {f}: shell opacity dipped to {opacity}"
        );
    }
    assert!(
        (h.rt.presented("app-settings-page-Utility").expect("page").0[1] - scrolled_y).abs() < 0.5,
        "open limit menu: scroll position shifted"
    );
    h.rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    for f in 0..30 {
        h.rt.frame(1.0 / 60.0);
        let (rect, opacity) =
            h.rt.presented("app-settings")
                .unwrap_or_else(|| panic!("close limit menu frame {f}: missing app-settings"));
        assert_eq!(
            rect, shell_before.0,
            "close limit menu frame {f}: shell moved/resized"
        );
        assert!(
            (opacity - 1.0).abs() < 0.001,
            "close limit menu frame {f}: shell opacity dipped to {opacity}"
        );
    }
    assert!(
        (h.rt.presented("app-settings-page-Utility").expect("page").0[1] - scrolled_y).abs() < 0.5,
        "close limit menu: scroll position shifted"
    );
    assert!(h.rt.state.app_settings.open, "settings still open");
}

#[test]
fn utility_picker_matches_composer_two_pane_width_at_1400x900() {
    let mut h = Harness::new("settings_utility_width", (1500.0, 900.0), None, false);
    seed_utility(&mut h);
    h.rt.update(|s, _| {
        s.select("b1");
    });
    h.serve();
    h.click("overview-toggle");
    h.rt.update(|s, tx| s.open_picker(tx));
    h.rt.frame(1.0 / 60.0);
    let composer_w = h.rt.presented("picker").expect("composer picker").0[2];
    h.rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);

    h.click("rail-settings");
    h.click("app-settings-nav-1-1");
    h.click("app-settings-utility-private-btn");
    let picker = h.rt.presented("picker").expect("settings picker").0;
    assert!(
        h.rt.presented("picker-providers").is_some(),
        "settings picker should show two-pane provider column at 1400x900"
    );
    assert!(
        (picker[2] - composer_w).abs() <= 0.5,
        "settings picker width {} != composer picker width {composer_w}",
        picker[2]
    );
    assert!(
        picker[0] >= 0.0
            && picker[1] >= 0.0
            && picker[0] + picker[2] <= 1400.0
            && picker[1] + picker[3] <= 900.0,
        "settings picker outside 1400x900 window: {picker:?}"
    );
}

#[test]
fn escape_closes_utility_list_then_settings() {
    let mut h = Harness::new("settings_utility_esc", (1500.0, 900.0), None, false);
    seed_utility(&mut h);
    h.click("rail-settings");
    h.click("app-settings-nav-1-1");
    h.click("app-settings-utility-private-btn");
    assert!(h.rt.state.app_settings.utility_picker.open);
    h.rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    assert!(
        !h.rt.state.app_settings.utility_picker.open,
        "first Escape closes picker"
    );
    assert!(
        h.rt.state.app_settings.open,
        "first Escape keeps Settings open"
    );
    h.rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    assert!(
        !h.rt.state.app_settings.open,
        "second Escape closes Settings"
    );
}
