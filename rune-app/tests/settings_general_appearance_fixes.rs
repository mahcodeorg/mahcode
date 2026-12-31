//! Regression tests for settings step 1 review fixes (#232):
//! - overview open by default for fresh and legacy prefs
//! - one source of truth for Place::Beside (header toggle, card collapse, Settings switch)
//! - reconnect and server switch keep the window-wide overview state
//! - failed PutUiState (HTTP 500) reverts to last known server value and keeps error + Try again
//! - menus (server, bot, model picker) fit cleanly at Large text size (wide and 390)

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::{AppPrefs, FontSizePref, SettingsSection};
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::settings::types::StampedCommand;
use mahcode_app::model::source::Source;
use mahcode_app::model::store::{self, Saved};
use mahcode_app::ui::overview::Place;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1500.0, 820.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1",
            "session_id": "s1",
            "name": "Builder",
            "icon": "avatar:202",
            "status": "idle",
            "kind": "personal",
            "selected_model": "anthropic/claude-opus-4-6"
        },
        {
            "id": "b2",
            "session_id": "s2",
            "name": "Reviewer",
            "icon": "avatar:216",
            "status": "idle",
            "kind": "personal"
        }
    ]);
    let models = json!([
        {
            "id": "anthropic/claude-opus-4-6",
            "name": "Claude Opus 4.6",
            "provider": "anthropic",
            "context_window": 200000,
            "reasoning_efforts": ["low", "medium", "high"],
            "secondary": false,
            "isActive": true
        },
        {
            "id": "openai/gpt-5.4",
            "name": "GPT-5.4",
            "provider": "openai",
            "context_window": 256000,
            "reasoning_efforts": ["low", "medium", "high"],
            "secondary": false,
            "isActive": false
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("models.json"), models.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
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
    fn new(name: &str, size: (f32, f32)) -> Self {
        let source = fixtures(name);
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

    fn reconnect_and_reload(&mut self) {
        let requests = &self.requests;
        let source = &self.source;
        self.rt.update(|s, _| {
            assert!(s.reconnect());
            s.retry();
            loader::serve_pending(s, requests, source);
        });
        self.serve();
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

#[test]
fn fresh_and_legacy_prefs_start_with_overview_open() {
    let fresh = AppPrefs::default();
    assert!(fresh.overview_open);

    let legacy: Saved = serde_json::from_str(r#"{"prefs":{"theme":"dark"}}"#).unwrap();
    assert!(legacy.prefs.overview_open);

    let migrated_closed: AppPrefs = serde_json::from_str(r#"{"right_panel_open":false}"#).unwrap();
    assert!(!migrated_closed.overview_open);

    // Holding both overview_open and right_panel_open loads without error, preferring overview_open.
    let both: AppPrefs =
        serde_json::from_str(r#"{"overview_open":false,"right_panel_open":true}"#).unwrap();
    assert!(!both.overview_open);

    // Serialization writes only overview_open (never right_panel_open).
    let serialized = serde_json::to_string(&both).unwrap();
    assert!(serialized.contains("\"overview_open\":false"));
    assert!(!serialized.contains("right_panel_open"));

    let (send, _rx) = mpsc::channel();
    let mut state = State::new("fresh_test".to_string(), send);
    assert!(state.overview.open_in(Place::Beside));
    state.restore(legacy);
    assert!(state.app_prefs.overview_open);
    assert!(state.overview.open_in(Place::Beside));
}

#[test]
fn message_animations_and_user_bubble_style_survive_load_save_load() {
    use mahcode_app::model::app_prefs::UserBubbleStyle;

    // Old data without the two new fields defaults to true and Neutral.
    let legacy: AppPrefs = serde_json::from_str(r#"{"right_panel_open":false}"#).unwrap();
    assert!(legacy.message_animations);
    assert_eq!(legacy.user_bubble_style, UserBubbleStyle::Neutral);

    // Non-default values survive load -> save -> load from new data with overview_open.
    let from_new: AppPrefs = serde_json::from_str(
        r#"{"overview_open":false,"message_animations":false,"user_bubble_style":"accent"}"#,
    )
    .unwrap();
    assert!(!from_new.overview_open);
    assert!(!from_new.message_animations);
    assert_eq!(from_new.user_bubble_style, UserBubbleStyle::Accent);
    let saved_new = serde_json::to_string(&from_new).unwrap();
    let reloaded_new: AppPrefs = serde_json::from_str(&saved_new).unwrap();
    assert_eq!(reloaded_new, from_new);

    // Non-default values survive load -> save -> load from old data with right_panel_open.
    let from_old: AppPrefs = serde_json::from_str(
        r#"{"right_panel_open":false,"message_animations":false,"user_bubble_style":"accent"}"#,
    )
    .unwrap();
    assert!(!from_old.overview_open);
    assert!(!from_old.message_animations);
    assert_eq!(from_old.user_bubble_style, UserBubbleStyle::Accent);
    let saved_old = serde_json::to_string(&from_old).unwrap();
    let reloaded_old: AppPrefs = serde_json::from_str(&saved_old).unwrap();
    assert_eq!(reloaded_old, from_old);
}

#[test]
fn closing_overview_via_header_and_collapse_survives_reconnect_and_shows_in_settings() {
    let mut h = Harness::new("overview_panel_sync", WIDE);
    let srv = Server {
        id: "srv-1".into(),
        name: "Local".into(),
        base_url: "http://127.0.0.1:1".into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    };
    h.rt.update(|s, _| {
        s.servers = ServerList {
            selected: Some("srv-1".into()),
            servers: vec![srv.clone()],
            ..ServerList::default()
        };
        s.active_server_id = Some("srv-1".into());
        s.select("b1");
    });
    h.serve();

    // Overview starts open by default.
    assert!(h.rt.state.app_prefs.overview_open);
    assert!(h.rt.state.overview.open_in(Place::Beside));
    assert!(h.rt.presented("overview-collapse").is_some());

    // Close via header toggle.
    h.click("overview-collapse");
    assert!(!h.rt.state.app_prefs.overview_open);
    assert!(!h.rt.state.overview.open_in(Place::Beside));
    assert!(h.rt.presented("overview-collapse").is_none());

    // Simulate reconnect (open_server(.., stay = true) -> restore).
    h.reconnect_and_reload();
    assert!(!h.rt.state.app_prefs.overview_open);
    assert!(!h.rt.state.overview.open_in(Place::Beside));

    // Open Settings -> Appearance and verify the switch reflects closed, then turn it back on.
    h.rt.update(|s, _| {
        s.open_app_settings(Some(SettingsSection::Appearance));
        s.sidebar.store.ui_state_loaded = true;
    });
    h.serve();
    let scroll_r = h.rt.presented("app-settings-scroll").unwrap().0;
    h.rt.wheel(
        scroll_r[0] + scroll_r[2] * 0.5,
        scroll_r[1] + scroll_r[3] * 0.5,
        -600.0,
    );
    h.settle();
    assert!(
        h.rt.presented("app-settings-panels-right-panel-open")
            .is_some()
    );
    h.click("app-settings-panels-right-panel-open");
    assert!(h.rt.state.app_prefs.overview_open);
    assert!(h.rt.state.overview.open_in(Place::Beside));

    // Close Settings, then close via the card's collapse button and verify reconnect keeps it closed.
    h.rt.update(|s, _| s.close_app_settings());
    h.serve();
    h.click("overview-collapse");
    assert!(!h.rt.state.app_prefs.overview_open);
    assert!(!h.rt.state.overview.open_in(Place::Beside));

    h.reconnect_and_reload();
    assert!(!h.rt.state.app_prefs.overview_open);
    assert!(!h.rt.state.overview.open_in(Place::Beside));
}

#[test]
fn switching_servers_keeps_window_wide_panel_choice() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("switch_keeps_panel");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let srv_a = Server {
        id: "srv-a".into(),
        name: "Alpha".into(),
        base_url: "http://127.0.0.1:1".into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    };
    let srv_b = Server {
        id: "srv-b".into(),
        name: "Beta".into(),
        base_url: "http://127.0.0.1:2".into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    };
    // Server B has a saved file with right_panel_open = true; switching to B must still keep
    // the current window's closed overview (kept_prefs).
    let path_b = dir.join("srv-b.json");
    store::save(
        &path_b,
        &Saved {
            prefs: AppPrefs {
                overview_open: true,
                ..AppPrefs::default()
            },
            ..Saved::default()
        },
    )
    .unwrap();

    let mut h = Harness::new("switch_panel_fx", WIDE);
    h.rt.update(|s, _| {
        s.servers = ServerList {
            selected: Some("srv-a".into()),
            servers: vec![srv_a.clone(), srv_b.clone()],
            ..ServerList::default()
        };
        s.active_server_id = Some("srv-a".into());
        s.servers_path = Some(dir.join("servers.json"));
        s.select("b1");
    });
    h.serve();

    h.click("overview-collapse");
    assert!(!h.rt.state.app_prefs.overview_open);
    assert!(!h.rt.state.overview.open_in(Place::Beside));

    h.rt.update(|s, _| {
        s.connect_to("srv-b");
    });
    h.serve();
    assert!(!h.rt.state.app_prefs.overview_open);
    assert!(!h.rt.state.overview.open_in(Place::Beside));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failed_put_ui_state_500_reverts_to_last_known_value_and_shows_try_again() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            if first_line.starts_with("GET /api/ui-state") {
                let body = json!({
                    "revision": 3,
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
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if first_line.starts_with("PUT /api/ui-state") {
                let body = r#"{"error":"boom"}"#;
                let resp = format!(
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else {
                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            }
        }
    });

    let mut h = Harness::new("put_ui_state_500", WIDE);
    let http_source = Source::Daemon(Client::new(&format!("http://127.0.0.1:{port}")));
    h.source = http_source;
    h.rt.update(|s, _| {
        s.open_app_settings(Some(SettingsSection::Appearance));
        s.retry_ui_state();
    });
    h.serve();

    assert!(h.rt.state.sidebar.store.ui_state_loaded);
    assert_eq!(
        h.rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    assert!(
        !h.rt
            .state
            .sidebar
            .store
            .ui_state
            .prefs
            .sidebar
            .show_archived
    );

    // Click "Status" -> fake server returns 500 -> reverts back to "project" and keeps error + Try again.
    h.click("app-settings-sidebar-group-by-1");
    assert_eq!(
        h.rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    assert!(h.rt.state.app_settings.ui_state_error.is_some());
    assert!(h.rt.presented("app-settings-appearance-error").is_some());
    assert!(h.rt.presented("app-settings-appearance-retry").is_some());

    // Toggle "Show archived" -> fake server returns 500 -> reverts back to false.
    h.click("app-settings-sidebar-show-archived");
    assert!(
        !h.rt
            .state
            .sidebar
            .store
            .ui_state
            .prefs
            .sidebar
            .show_archived
    );
    assert!(h.rt.presented("app-settings-appearance-retry").is_some());

    drop(server);
}

#[test]
fn menus_fit_without_clipping_at_large_wide_and_390() {
    let assert_fits = |rt: &Runtime<State>, key: &str, win: (f32, f32)| {
        let (r, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing menu/picker {key}"));
        assert!(
            r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= win.0 && r[1] + r[3] <= win.1,
            "{key} overflows window {win:?}: {r:?}"
        );
    };

    // Wide (1200x820) at Large
    let mut h = Harness::new("menus_large_wide", WIDE);
    h.rt.update(|s, _| {
        s.set_font_size_pref(FontSizePref::Large);
        s.select("b1");
        s.toggle_server_menu();
    });
    h.serve();
    assert_fits(&h.rt, "server-menu", WIDE);

    // Close server menu, open bot menu
    h.rt.update(|s, tx| {
        s.close_server_menu(tx, false);
        s.sidebar.tab = mahcode_app::ui::sidebar::Tab::Personal;
    });
    h.serve();
    h.rt.update(|s, tx| {
        let _ = tx;
        s.open_bot_menu(
            "b1".into(),
            mahcode_app::ui::kit::MenuAnchor::Point([100.0, 200.0]),
            None,
        );
    });
    h.serve();
    assert_fits(&h.rt, "bot-action-menu", WIDE);

    // Close bot menu, open model picker
    h.rt.update(|s, tx| {
        s.close_bot_menu(tx, false);
        s.open_picker(tx);
    });
    h.serve();
    assert_fits(&h.rt, "picker", WIDE);

    // Narrow 390x844 at Large
    let mut h_phone = Harness::new("menus_large_390", PHONE);
    h_phone.rt.update(|s, _| {
        s.set_font_size_pref(FontSizePref::Large);
        s.select("b1");
    });
    h_phone.serve();
    h_phone.rt.update(|s, tx| {
        s.open_picker(tx);
    });
    h_phone.serve();
    assert_fits(&h_phone.rt, "picker", PHONE);
    assert!(!h_phone.rt.has_layer_effects_in_chunks());
}
