//! Tests for the MCP servers settings page: no-session notice, list, empty, error,
//! and `?refresh=1` HTTP behavior.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::{FontSizePref, SettingsSection};
use mahcode_app::model::settings::mcp::session_mcp_path;
use mahcode_app::model::settings::types::StampedCommand;
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(name: &str, mcp_json: Option<serde_json::Value>, mcp_error: Option<&str>) -> Source {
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
    if let Some(mcp) = mcp_json {
        std::fs::write(dir.join("mcp.json"), mcp.to_string()).unwrap();
    }
    if let Some(err) = mcp_error {
        std::fs::write(dir.join("mcp.error"), err).unwrap();
    }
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
        state.open_app_settings(Some(SettingsSection::Mcp));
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
fn mcp_path_builder_uses_refresh_query_only_when_requested() {
    assert_eq!(session_mcp_path("s1", false), "/api/sessions/s1/mcp");
    assert_eq!(
        session_mcp_path("s1", true),
        "/api/sessions/s1/mcp?refresh=1"
    );
    assert_eq!(
        session_mcp_path("ses/1 2", true),
        "/api/sessions/ses%2F1%202/mcp?refresh=1"
    );
}

#[test]
fn mcp_no_session_shows_notice() {
    let source = fixtures("mcp_no_session", Some(json!([])), None);
    let h = Harness::new(source, WIDE, true, None, FontSizePref::Default);
    assert!(h.rt.presented("app-settings-mcp-no-session").is_some());
    assert!(h.rt.presented("app-settings-mcp-refresh").is_none());
    assert!(h.rt.presented("app-settings-mcp-list").is_none());
    assert!(!h.rt.has_layer_effects_in_chunks());
}

#[test]
fn mcp_list_renders_rows_across_sizes_and_font_scales() {
    let payload = json!([
        {
            "name": "filesystem",
            "source": ".mcp.json",
            "status": "connected (14 tools)"
        },
        {
            "name": "very-long-internal-enterprise-observability-and-metrics-collector-server",
            "source": "opencode.json",
            "status": "failed: connection timed out after 10000ms waiting for stdio handshake"
        }
    ]);
    for (size, dark, font_size) in [
        (WIDE, true, FontSizePref::Default),
        (PHONE, false, FontSizePref::Default),
        (PHONE, true, FontSizePref::Large),
    ] {
        let source = fixtures(
            &format!("mcp_list_{}_{dark}_{font_size:?}", size.0),
            Some(payload.clone()),
            None,
        );
        let h = Harness::new(source, size, dark, Some("b1"), font_size);
        assert!(h.rt.presented("app-settings-mcp-refresh").is_some());
        assert!(h.rt.presented("app-settings-mcp-list").is_some());
        assert!(h.rt.presented("app-settings-mcp-row-0").is_some());
        assert!(h.rt.presented("app-settings-mcp-row-1").is_some());
        assert!(h.rt.presented("app-settings-mcp-no-session").is_none());
        assert!(h.rt.presented("app-settings-mcp-empty").is_none());
        assert!(h.rt.presented("app-settings-mcp-error").is_none());
        assert!(!h.rt.has_layer_effects_in_chunks());
    }
}

#[test]
fn mcp_empty_list_shows_empty_notice() {
    let source = fixtures("mcp_empty", Some(json!([])), None);
    let h = Harness::new(source, WIDE, true, Some("b1"), FontSizePref::Default);
    assert!(h.rt.presented("app-settings-mcp-refresh").is_some());
    assert!(h.rt.presented("app-settings-mcp-empty").is_some());
    assert!(h.rt.presented("app-settings-mcp-list").is_none());
    assert!(!h.rt.has_layer_effects_in_chunks());
}

#[test]
fn mcp_error_shows_danger_notice() {
    let source = fixtures("mcp_error", None, Some("daemon unreachable"));
    let h = Harness::new(source, WIDE, true, Some("b1"), FontSizePref::Default);
    assert!(h.rt.presented("app-settings-mcp-refresh").is_some());
    assert!(h.rt.presented("app-settings-mcp-error").is_some());
    assert!(h.rt.presented("app-settings-mcp-list").is_none());
    assert!(!h.rt.has_layer_effects_in_chunks());
}

#[test]
fn mcp_initial_load_is_cached_and_refresh_uses_refresh_query() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen_paths);

    let handle = std::thread::spawn(move || {
        for i in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first_line = String::new();
            reader.read_line(&mut first_line).unwrap();
            let path = first_line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_owned();
            seen_clone.lock().unwrap().push(path);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
            }
            let body = if i == 0 {
                json!([{
                    "name": "filesystem",
                    "source": ".mcp.json",
                    "status": "cached"
                }])
            } else {
                json!([{
                    "name": "filesystem",
                    "source": ".mcp.json",
                    "status": "connected (14 tools)"
                }])
            }
            .to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
    });

    let source = Source::Daemon(Client::new(&format!("http://{addr}")));
    let (send, requests) = mpsc::channel();
    let (pref_tx, pref_rx) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.preferences.connect(pref_tx);
    // Seed a bot directly so we don't hit the mock HTTP server for /api/bots.
    state.bots = serde_json::from_value(json!([{
        "id": "b1",
        "session_id": "s1",
        "name": "Builder",
        "icon": "avatar:202",
        "status": "idle",
        "kind": "project"
    }]))
    .unwrap();
    state.bots_loaded = true;
    state.select("b1");
    state.open_app_settings(Some(SettingsSection::Mcp));

    let mut spec = AppSpec::without_init("test", WIDE, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(WIDE, Env::new(true, 1.0));

    let serve = |rt: &mut Runtime<State>| {
        for _ in 0..3 {
            for _ in 0..6 {
                rt.frame(1.0 / 60.0);
            }
            let _ = requests.try_iter().count();
            rt.update(|st, _| {
                preferences::serve_pending(st, &pref_rx, &source);
            });
        }
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
    };

    serve(&mut rt);
    assert_eq!(rt.state.app_settings.mcp_servers[0].status, "cached");

    rt.click("app-settings-mcp-refresh");
    serve(&mut rt);
    assert_eq!(
        rt.state.app_settings.mcp_servers[0].status,
        "connected (14 tools)"
    );

    handle.join().unwrap();
    let paths = seen_paths.lock().unwrap();
    assert_eq!(
        *paths,
        vec![
            "/api/sessions/s1/mcp".to_owned(),
            "/api/sessions/s1/mcp?refresh=1".to_owned(),
        ]
    );
}
