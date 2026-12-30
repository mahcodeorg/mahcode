//! Tests for the Server settings page: active daemon info, relay vs direct badge,
//! Manage servers action, and 390 px phone layout.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::app_prefs::{FontSizePref, SettingsSection};
use mahcode_app::model::servers::{Server, ServerList};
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
    std::fs::write(dir.join("bots.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
    std::fs::write(dir.join("health.json"), r#"{"ok":true,"version":"0.9.42"}"#).unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    pref_rx: Receiver<StampedCommand>,
    source: Source,
}

impl Harness {
    fn new(source: Source, size: (f32, f32), dark: bool, font_size: FontSizePref) -> Self {
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.app_prefs.font_size = font_size;
        state.servers = ServerList {
            servers: vec![Server {
                id: "srv-1".to_owned(),
                name: "Studio Mac".to_owned(),
                base_url: "http://127.0.0.1:4141".to_owned(),
                ..Default::default()
            }],
            selected: Some("srv-1".to_owned()),
            ..Default::default()
        };
        state.active_server_id = Some("srv-1".to_owned());
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.open_app_settings(Some(SettingsSection::Server));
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
            self.rt.update(|state, _| {
                loader::serve_pending(state, &self.requests, &self.source);
                preferences::serve_pending(state, &self.pref_rx, &self.source);
            });
        }
        self.settle();
    }
}

#[test]
fn server_renders_on_wide_and_phone_and_opens_manage_servers() {
    for (size, dark, font_size) in [
        (WIDE, true, FontSizePref::Default),
        (PHONE, false, FontSizePref::Default),
        (PHONE, true, FontSizePref::Large),
    ] {
        let source = fixtures(&format!("server_{}_{dark}_{font_size:?}", size.0));
        let mut h = Harness::new(source, size, dark, font_size);
        assert!(h.rt.presented("app-settings-server-group").is_some());
        assert!(h.rt.presented("app-settings-server-card").is_some());
        assert!(h.rt.presented("app-settings-server-manage").is_some());
        let texts: String =
            h.rt.elements()
                .into_iter()
                .filter_map(|e| e.text.or(e.label))
                .collect::<Vec<_>>()
                .join("\n");
        assert!(texts.contains("Studio Mac"));
        assert!(texts.contains("Local"));
        assert!(texts.contains("http://127.0.0.1:4141 · v0.9.42"));
        assert!(!h.rt.has_layer_effects_in_chunks());
        if size == PHONE {
            let (rect, _) =
                h.rt.presented("app-settings-page-Server")
                    .expect("server page presented");
            assert!(
                rect[2] <= PHONE.0 + 0.5,
                "phone page width {} exceeds 390",
                rect[2]
            );
        }
        h.rt.click("app-settings-server-manage");
        h.settle();
        assert!(h.rt.state.servers_ui.manage_open);
    }

    // Switching to a relay server shows the "Relay" badge with "via relay" label.
    let source = fixtures("server_relay");
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);
    h.rt.update(|state, _| {
        state.servers.servers[0]
            .extra
            .insert("kind".into(), json!("relay"));
        state.servers.servers[0].extra.insert(
            "relay".into(),
            json!({
                "relayUrl": "https://relay.example.com",
                "machineId": "m1",
                "daemonKey": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "deviceId": "d1"
            }),
        );
    });
    h.settle();
    let texts: String =
        h.rt.elements()
            .into_iter()
            .filter_map(|e| e.text.or(e.label))
            .collect::<Vec<_>>()
            .join("\n");
    assert!(texts.contains("Relay"));
    assert!(texts.contains("via relay"));
}
