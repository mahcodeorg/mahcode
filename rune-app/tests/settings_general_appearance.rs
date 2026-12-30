//! Tests for General and Appearance settings pages, prefs persistence, composer send key,
//! Theme::with_font_size, panel layout helpers, and UI-state sync.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::app_prefs::{AppPrefs, FontSizePref, SettingsSection, ThemePref};
use mahcode_app::model::settings::types::StampedCommand;
use mahcode_app::model::source::Source;
use mahcode_app::model::store::Saved;
use mahcode_app::ui::app_settings::panels;
use mahcode_app::ui::kit::{Theme, size};
use mahcode_app::ui::overview::Overview;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(name: &str, ui_state: Option<serde_json::Value>) -> Source {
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
    if let Some(ui) = ui_state {
        std::fs::write(dir.join("ui-state.json"), ui.to_string()).unwrap();
    }
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    pref_rx: Receiver<StampedCommand>,
    source: Source,
    saved: Vec<Saved>,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), ui_state: Option<serde_json::Value>) -> Self {
        let source = fixtures(name, ui_state);
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.persists = true;
        state.preferences.connect(pref_tx);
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
            pref_rx,
            source,
            saved: Vec::new(),
        };
        h.serve();
        h
    }

    fn settle(&mut self) {
        for _ in 0..8 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..3 {
            self.settle();
            for req in self.requests.try_iter().collect::<Vec<_>>() {
                if let Request::Save(doc) = req {
                    self.saved.push(doc);
                }
            }
            let pref_rx = &self.pref_rx;
            let source = &self.source;
            self.rt.update(|state, _| {
                preferences::serve_pending(state, pref_rx, source);
            });
        }
    }

    fn click(&mut self, key: &str) {
        let (rect, _) = self
            .rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing element {key}"));
        let (cx, cy) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        self.rt.pointer_move(cx, cy);
        self.rt.pointer_down(cx, cy);
        self.rt.pointer_up(cx, cy);
        self.serve();
    }
}

fn mod_enter() -> Mods {
    if cfg!(target_os = "macos") {
        Mods {
            cmd: true,
            ..Mods::default()
        }
    } else {
        Mods {
            ctrl: true,
            ..Mods::default()
        }
    }
}

#[test]
fn app_prefs_persist_and_reload_with_send_on_enter_default() {
    let legacy_json = r#"{"prefs":{"theme":"dark"}}"#;
    let legacy: Saved = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(legacy.prefs.theme, ThemePref::Dark);
    assert_eq!(legacy.prefs.font_size, FontSizePref::Default);
    assert!(legacy.prefs.send_on_enter);

    let prefs = AppPrefs {
        theme: ThemePref::Light,
        font_size: FontSizePref::Large,
        send_on_enter: false,
        sidebar_open: false,
        right_panel_open: true,
        ..AppPrefs::default()
    };
    assert!(legacy.prefs.sidebar_open);
    assert!(legacy.prefs.right_panel_open);
    let saved = Saved {
        prefs: prefs.clone(),
        ..Saved::default()
    };
    let encoded = serde_json::to_string(&saved).unwrap();
    let decoded: Saved = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.prefs, prefs);
}

#[test]
fn theme_with_font_size_changes_rendered_sizes() {
    let compact = Theme::with_font_size(true, FontSizePref::Compact);
    let default = Theme::with_font_size(true, FontSizePref::Default);
    let large = Theme::with_font_size(true, FontSizePref::Large);

    assert!(compact.font_scale < default.font_scale && default.font_scale < large.font_scale);
    assert!(compact.text(size::BODY, 400.0).size < default.text(size::BODY, 400.0).size);
    assert!(default.text(size::BODY, 400.0).size < large.text(size::BODY, 400.0).size);
    assert!(compact.mono(size::SMALL).size < large.mono(size::SMALL).size);
    assert!(compact.kit.ty.body.size < large.kit.ty.body.size);
    assert!(compact.kit.ty.mono.size < large.kit.ty.mono.size);
}

#[test]
fn panel_layout_helpers_control_sidebar_and_right_panel() {
    let mut prefs = AppPrefs::default();
    assert!(panels::sidebar_visible(&prefs, true));
    assert!(!panels::sidebar_visible(&prefs, false));
    assert_eq!(panels::sidebar_inset(&prefs, true, 300.0), 300.0);

    prefs.sidebar_open = false;
    assert!(!panels::sidebar_visible(&prefs, true));
    assert!(!panels::sidebar_visible(&prefs, false));
    assert_eq!(panels::sidebar_inset(&prefs, true, 300.0), 0.0);

    let mod_b = if cfg!(target_os = "macos") {
        Mods {
            cmd: true,
            ..Mods::default()
        }
    } else {
        Mods {
            ctrl: true,
            ..Mods::default()
        }
    };
    assert!(panels::is_toggle_sidebar_shortcut(
        &Key::Text("b".into()),
        mod_b
    ));
    assert!(!panels::is_toggle_sidebar_shortcut(
        &Key::Text("b".into()),
        Mods::default()
    ));

    let mut overview = Overview::default();
    prefs.right_panel_open = true;
    panels::sync_right_panel(&prefs, &mut overview);
    assert!(overview.open_in(mahcode_app::ui::overview::Place::Beside));

    prefs.right_panel_open = false;
    panels::sync_right_panel(&prefs, &mut overview);
    assert!(!overview.open_in(mahcode_app::ui::overview::Place::Beside));
}

#[test]
fn set_font_size_pref_invalidates_chat_virtual_rows_revision() {
    let mut h = Harness::new("font_size_revision", WIDE, None);
    h.rt.update(|s, _| s.select("b1"));
    h.serve();
    let before = h.rt.state.chats.get("s1").map(|c| c.revision).unwrap_or(0);
    h.rt.update(|s, _| s.set_font_size_pref(FontSizePref::Large));
    let after = h.rt.state.chats.get("s1").map(|c| c.revision).unwrap_or(0);
    assert_eq!(h.rt.state.app_prefs.font_size, FontSizePref::Large);
    assert!(
        after > before,
        "chat.revision should bump so virtual_rows re-measures"
    );
}

#[test]
fn send_key_setting_changes_composer_enter_vs_mod_enter() {
    let mut h = Harness::new("send_key_composer", WIDE, None);
    h.rt.update(|s, _| s.select("b1"));
    h.serve();

    // Default: Enter sends, Shift+Enter adds a newline.
    assert!(h.rt.state.app_prefs.send_on_enter);
    h.click("draft");
    h.rt.ime(Ime::Commit("hello".into()));
    h.settle();
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    h.settle();
    assert_eq!(h.rt.state.draft.text, "hello\n");

    // Switch to Cmd+Enter / Ctrl+Enter in General settings.
    h.rt.update(|s, _| s.open_app_settings(Some(SettingsSection::General)));
    h.serve();
    assert!(h.rt.presented("app-settings-send-key-1").is_some());
    assert!(h.rt.presented("app-settings-status-bar-notice").is_none());
    h.click("app-settings-send-key-1");
    assert!(!h.rt.state.app_prefs.send_on_enter);
    assert!(
        h.saved.iter().any(|s| !s.prefs.send_on_enter),
        "send_on_enter=false should be persisted"
    );

    // Close settings and test composer with send_on_enter = false:
    // plain Enter now inserts a newline instead of submitting.
    h.rt.update(|s, _| s.close_app_settings());
    h.serve();
    h.click("draft");
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.settle();
    assert_eq!(h.rt.state.draft.text, "hello\n\n");

    // Mod+Enter triggers send (clears draft or queues send).
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: mod_enter(),
    });
    h.serve();
    assert!(
        h.rt.state.draft.text.is_empty() || h.rt.state.has_pending_send("s1"),
        "Mod+Enter should submit the composer when send_on_enter is false"
    );
}

#[test]
fn appearance_page_renders_states_and_updates_sidebar_prefs_via_fake_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        // Expect one PUT /api/ui-state that returns updated revision 2.
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("PUT /api/ui-state"));
            let body = json!({
                "revision": 2,
                "prefs": {
                    "sidebar": {
                        "group_by": "status",
                        "sort": "name",
                        "show_archived": true,
                        "show_external_worktrees": false,
                        "show_empty_primary": true,
                        "show_models": true
                    },
                    "panels": {
                        "sidebar_open": true,
                        "sidebar_width": 336.0,
                        "right_panel_open": false,
                        "right_panel_tab": "changes",
                        "right_panel_width": 420.0,
                        "status_bar_visible": true
                    }
                }
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let source = Source::Daemon(mahcode_app::model::api::Client::new(&format!(
        "http://{addr}"
    )));
    let put_res = mahcode_app::model::settings::api::put_ui_state(
        &source,
        1,
        &json!({ "prefs": { "sidebar": { "group_by": "status" } } }),
    )
    .unwrap();
    assert_eq!(put_res.revision, 2);
    assert_eq!(put_res.prefs.sidebar.group_by, "status");
    assert!(put_res.prefs.sidebar.show_archived);
    server.join().unwrap();

    // Also verify Appearance page UI states (loaded, error + Try again, loading, phone 390, no layer effects).
    let ui_doc = json!({
        "revision": 1,
        "prefs": {
            "sidebar": {
                "group_by": "project",
                "sort": "manual",
                "show_archived": false,
                "show_external_worktrees": false,
                "show_empty_primary": true,
                "show_models": true
            }
        }
    });
    let mut h = Harness::new("appearance_states", PHONE, Some(ui_doc));
    h.rt.update(|s, _| {
        s.sidebar.store.ui_state_loaded = true;
        s.open_app_settings(Some(SettingsSection::Appearance));
        s.app_settings.phone_menu = false;
    });
    h.serve();
    assert!(!h.rt.has_layer_effects_in_chunks());
    assert!(h.rt.presented("app-settings-theme-0").is_some());
    assert!(h.rt.presented("app-settings-sidebar-group-by-1").is_some());
    assert!(
        h.rt.presented("app-settings-sidebar-show-archived")
            .is_some()
    );

    // Clicking "Status" in Group by updates sidebar prefs and queues PutUiState; with no
    // PutUiState handler in this fixture harness, the failed save reverts to "project" and
    // sets ui_state_error.
    h.click("app-settings-sidebar-group-by-1");
    assert_eq!(
        h.rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    assert!(h.rt.state.app_settings.ui_state_error.is_some());

    // Error state shows "Try again" button.
    h.rt.update(|s, _| {
        s.app_settings.ui_state_error = Some("daemon offline".to_owned());
    });
    h.settle();
    assert!(h.rt.presented("app-settings-appearance-error").is_some());
    assert!(h.rt.presented("app-settings-appearance-retry").is_some());
    h.click("app-settings-appearance-retry");
    assert!(h.rt.state.app_settings.ui_state_error.is_none());

    // Loading state when not yet loaded.
    h.rt.update(|s, _| {
        s.sidebar.store.ui_state_loaded = false;
        s.app_settings.ui_state_loading = true;
        s.app_settings.ui_state_error = None;
    });
    h.settle();
    assert!(h.rt.presented("app-settings-appearance-loading").is_some());
}

#[test]
fn appearance_text_size_and_panels_really_work_in_app() {
    let mut h = Harness::new("appearance_wired", WIDE, None);
    h.rt.update(|s, _| {
        s.select("b1");
        s.open_app_settings(Some(SettingsSection::Appearance));
    });
    h.serve();

    // Text size row is visible and changes font_size + chat.revision.
    assert!(h.rt.presented("app-settings-font-size-2").is_some());
    let rev_before = h.rt.state.chats.get("s1").map(|c| c.revision).unwrap_or(0);
    h.click("app-settings-font-size-2");
    assert_eq!(h.rt.state.app_prefs.font_size, FontSizePref::Large);
    let rev_after = h.rt.state.chats.get("s1").map(|c| c.revision).unwrap_or(0);
    assert!(rev_after > rev_before);

    // Scroll down to Panels section, then toggle sidebar_open.
    let scroll_r = h.rt.presented("app-settings-scroll").unwrap().0;
    h.rt.wheel(
        scroll_r[0] + scroll_r[2] * 0.5,
        scroll_r[1] + scroll_r[3] * 0.5,
        -600.0,
    );
    h.settle();
    assert!(h.rt.presented("app-settings-panels-sidebar-open").is_some());
    assert!(
        h.rt.presented("app-settings-panels-right-panel-open")
            .is_some()
    );
    h.click("app-settings-panels-sidebar-open");
    assert!(!h.rt.state.app_prefs.sidebar_open);
    h.rt.update(|s, _| s.close_app_settings());
    h.serve();

    // Sidebar is hidden and "Show sidebar" button is visible; clicking it restores sidebar.
    assert!(h.rt.presented("sidebar-tabs").is_none());
    assert!(h.rt.presented("show-sidebar").is_some());
    h.click("show-sidebar");
    assert!(h.rt.state.app_prefs.sidebar_open);
    assert!(h.rt.presented("sidebar-tabs").is_some());

    // Mod+B shortcut toggles sidebar hidden and back.
    let mod_b = if cfg!(target_os = "macos") {
        Mods {
            cmd: true,
            ..Mods::default()
        }
    } else {
        Mods {
            ctrl: true,
            ..Mods::default()
        }
    };
    h.rt.key(KeyEvent {
        key: Key::Text("b".into()),
        mods: mod_b,
    });
    h.serve();
    assert!(!h.rt.state.app_prefs.sidebar_open);
    assert!(h.rt.presented("show-sidebar").is_some());
    h.rt.key(KeyEvent {
        key: Key::Text("b".into()),
        mods: mod_b,
    });
    h.serve();
    assert!(h.rt.state.app_prefs.sidebar_open);
    assert!(h.rt.presented("sidebar-tabs").is_some());
}

#[test]
fn appearance_sort_segment_fits_without_truncation_at_390_and_large() {
    let ui_doc = json!({
        "revision": 1,
        "prefs": {
            "sidebar": {
                "group_by": "project",
                "sort": "manual"
            }
        }
    });
    let mut h = Harness::new("appearance_390_large", PHONE, Some(ui_doc));
    h.rt.update(|s, _| {
        s.sidebar.store.ui_state_loaded = true;
        s.set_font_size_pref(FontSizePref::Large);
        s.open_app_settings(Some(SettingsSection::Appearance));
        s.app_settings.phone_menu = false;
    });
    h.serve();

    let bar = h.rt.presented("app-settings-sidebar-sort").unwrap().0;
    let seg2 = h.rt.presented("app-settings-sidebar-sort-2").unwrap().0;
    assert!(
        bar[0] >= 0.0 && bar[0] + bar[2] <= PHONE.0,
        "sort segmented control must fit within 390px phone width: {bar:?}"
    );
    assert!(
        seg2[2] >= 120.0 && seg2[0] + seg2[2] <= bar[0] + bar[2],
        "Recent (rows move) segment should fit its full label inside bar: {seg2:?} vs {bar:?}"
    );
}
