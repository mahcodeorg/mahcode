//! Tests for the Devices & relay settings page: relay status, paired devices list,
//! failed load + retry, confirm-before-revoke + DELETE, late reply ignored, and 390 px layout.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::{FontSizePref, SettingsSection};
use mahcode_app::model::settings::devices::RelayDevice;
use mahcode_app::model::settings::types::{RelayStatus, Reply, StampedCommand, StampedReply};
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(
    name: &str,
    devices_json: serde_json::Value,
    relay_json: serde_json::Value,
    devices_error: Option<&str>,
) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bots.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
    std::fs::write(dir.join("relay_devices.json"), devices_json.to_string()).unwrap();
    std::fs::write(dir.join("relay-status.json"), relay_json.to_string()).unwrap();
    if let Some(err) = devices_error {
        std::fs::write(dir.join("relay_devices.error"), err).unwrap();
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
    fn new(source: Source, size: (f32, f32), dark: bool, font_size: FontSizePref) -> Self {
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.app_prefs.font_size = font_size;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.open_app_settings(Some(SettingsSection::Devices));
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
fn devices_renders_relay_and_list_on_wide_and_phone() {
    let devices = json!([
        {
            "id": "d1",
            "name": "Alice's Very Long iPhone Name That Should Truncate Cleanly",
            "platform": "iOS",
            "fingerprint": "ab12:cd34:ef56",
            "last_seen_at": 1700000000,
            "current": true
        },
        {
            "id": "d2",
            "name": "Work Laptop",
            "platform": "macOS",
            "fingerprint": "ef56:7890",
            "last_seen_at": "2026-12-30T10:00:00Z",
            "current": false
        }
    ]);
    let relay = json!({
        "state": "online",
        "relay_url": "https://relay.example.com",
        "machine_name": "studio-mac",
        "last_error": null
    });
    for (size, dark, font_size) in [
        (WIDE, true, FontSizePref::Default),
        (PHONE, false, FontSizePref::Default),
        (PHONE, true, FontSizePref::Large),
    ] {
        let source = fixtures(
            &format!("devices_render_{}_{dark}_{font_size:?}", size.0),
            devices.clone(),
            relay.clone(),
            None,
        );
        let h = Harness::new(source, size, dark, font_size);
        assert!(h.rt.presented("app-settings-devices-relay-group").is_some());
        assert!(h.rt.presented("app-settings-devices-list-group").is_some());
        assert!(h.rt.presented("app-settings-devices-row-0").is_some());
        assert!(h.rt.presented("app-settings-devices-row-1").is_some());
        let texts: String =
            h.rt.elements()
                .into_iter()
                .filter_map(|e| e.text.or(e.label))
                .collect::<Vec<_>>()
                .join("\n");
        assert!(texts.contains("Online"));
        assert!(texts.contains("https://relay.example.com"));
        assert!(texts.contains("studio-mac"));
        assert!(texts.contains("this device"));
        assert!(!h.rt.has_layer_effects_in_chunks());
        if size == PHONE {
            for key in ["app-settings-page-Devices", "app-settings-devices-row-0"] {
                let (rect, _) = h.rt.presented(key).expect("key presented");
                assert!(
                    rect[2] <= PHONE.0 + 0.5,
                    "{key} width {} exceeds 390",
                    rect[2]
                );
            }
        }
    }
}

#[test]
fn devices_failed_load_shows_retry() {
    let source = fixtures("devices_err", json!([]), json!({}), Some("relay offline"));
    let mut h = Harness::new(source.clone(), WIDE, true, FontSizePref::Default);
    assert!(h.rt.presented("app-settings-devices-error").is_some());
    assert!(h.rt.presented("app-settings-devices-retry").is_some());

    if let Source::Fixtures(dir) = &source {
        std::fs::remove_file(dir.join("relay_devices.error")).unwrap();
    }
    h.rt.click("app-settings-devices-retry");
    h.serve();
    assert!(h.rt.presented("app-settings-devices-error").is_none());
    assert!(h.rt.presented("app-settings-devices-empty").is_some());
}

#[test]
fn devices_revoke_asks_first_and_sends_delete_on_confirm() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);

    let handle = std::thread::spawn(move || {
        while !stop_clone.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first_line = String::new();
            let _ = reader.read_line(&mut first_line);
            let mut parts = first_line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let path = parts.next().unwrap_or_default().to_owned();
            if path.starts_with("/api/v1/relay") {
                seen_clone
                    .lock()
                    .unwrap()
                    .push((method.clone(), path.clone()));
            }
            let reply_json = if path == "/api/v1/relay/devices" {
                json!([
                    {
                        "id": "dev-1",
                        "name": "My Phone",
                        "platform": "iOS",
                        "fingerprint": "1122:3344",
                        "last_seen_at": 1700000000,
                        "current": false
                    }
                ])
                .to_string()
            } else if path == "/api/v1/relay/status" {
                json!({
                    "state": "online",
                    "relay_url": "https://relay.example.com",
                    "machine_name": "studio"
                })
                .to_string()
            } else if path == "/api/bots" || path == "/api/sessions" {
                "[]".to_owned()
            } else {
                "{}".to_owned()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply_json.len(),
                reply_json
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let source = Source::Daemon(Client::new(&format!("http://{addr}")));
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Click revoke -> asks first, sends nothing on cancel.
    let before = seen.lock().unwrap().len();
    h.rt.click("app-settings-devices-revoke-0");
    h.settle();
    assert!(
        h.rt.find("app-settings-devices-confirm-revoke-confirm")
            .is_some()
    );
    assert_eq!(seen.lock().unwrap().len(), before);
    h.rt.click("app-settings-devices-confirm-revoke-cancel");
    h.settle();
    assert!(
        h.rt.find("app-settings-devices-confirm-revoke-confirm")
            .is_none()
    );
    assert_eq!(seen.lock().unwrap().len(), before);

    // Confirm -> DELETE /api/v1/relay/devices/dev-1
    h.rt.click("app-settings-devices-revoke-0");
    h.settle();
    h.rt.click("app-settings-devices-confirm-revoke-confirm");
    h.serve();
    assert!(h.rt.presented("app-settings-devices-empty").is_some());

    drop(h);
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    let calls = seen.lock().unwrap();
    assert!(
        calls
            .iter()
            .any(|(m, p)| m == "DELETE" && p == "/api/v1/relay/devices/dev-1")
    );
}

#[test]
fn devices_late_reply_ignored_after_section_switch_or_stale_seq() {
    let source = fixtures("devices_stale", json!([]), json!({}), None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);
    let mut stale_seq = 0u64;
    h.rt.update(|state, _| {
        stale_seq = state.app_settings.devices.seq;
        state.select_app_settings_section(SettingsSection::General);
    });
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::DevicesSettingsLoaded {
                seq: stale_seq,
                devices: Ok(vec![RelayDevice {
                    id: "stale".to_owned(),
                    name: "Stale".to_owned(),
                    ..Default::default()
                }]),
                relay: Ok(RelayStatus::default()),
            },
        });
        assert_eq!(
            state.app_settings.devices.devices.as_ref().map(Vec::len),
            Some(0)
        );
    });
}

#[test]
fn devices_leaving_mid_revoke_clears_revoking_and_server_switch_ignores_late_reply() {
    let devices = json!([{
        "id": "d1",
        "name": "Current Phone",
        "platform": "iOS",
        "fingerprint": "11:22",
        "current": true
    }]);
    let source = fixtures("devices_mid_revoke", devices, json!({}), None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Current device shows "must be paired again" prompt.
    h.rt.click("app-settings-devices-revoke-0");
    h.settle();
    let texts: String =
        h.rt.elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
    assert!(texts.contains("must be paired again"));
    h.rt.click("app-settings-devices-confirm-revoke-cancel");
    h.settle();

    // Start revoke, leave section mid-action -> revoking clears.
    h.rt.update(|state, _| {
        state.app_settings.devices.revoking = Some("d1".to_owned());
        let old_seq = state.app_settings.devices.seq;
        state.select_app_settings_section(SettingsSection::General);
        assert!(state.app_settings.devices.revoking.is_none());
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::RelayDeviceRevoked {
                seq: old_seq,
                id: "d1".to_owned(),
                result: Ok(()),
            },
        });
        assert_eq!(
            state.app_settings.devices.devices.as_ref().map(Vec::len),
            Some(1)
        );
    });

    // Simulate failed revoke -> keeps list and shows error notice.
    h.rt.update(|state, _| {
        state.select_app_settings_section(SettingsSection::Devices);
        let seq = state.app_settings.devices.seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::RelayDeviceRevoked {
                seq,
                id: "d1".to_owned(),
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "revoke failed".to_owned(),
                }),
            },
        });
        assert_eq!(
            state.app_settings.devices.devices.as_ref().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            state.app_settings.devices.error.as_deref(),
            Some("revoke failed")
        );
    });

    // Server switch bumps generation and drops late reply from old server.
    h.rt.update(|state, _| {
        let old_gen = state.generation;
        state.generation = state.generation.wrapping_add(1);
        state.app_settings = Default::default();
        state.apply_preferences(StampedReply {
            generation: old_gen,
            reply: Reply::DevicesSettingsLoaded {
                seq: 0,
                devices: Ok(vec![RelayDevice {
                    id: "old".to_owned(),
                    name: "Old".to_owned(),
                    ..Default::default()
                }]),
                relay: Ok(RelayStatus::default()),
            },
        });
        assert!(state.app_settings.devices.devices.is_none());
    });
}

#[test]
fn devices_revoke_during_load_clears_loading_and_ignores_stale_load() {
    let devices = json!([
        {
            "id": "d1",
            "name": "Phone",
            "platform": "iOS",
            "fingerprint": "1122:3344",
            "last_seen_at": 1700000000,
            "current": false
        },
        {
            "id": "d2",
            "name": "Laptop",
            "platform": "macOS",
            "fingerprint": "5566:7788",
            "last_seen_at": 1700000000,
            "current": true
        }
    ]);
    let relay = json!({ "state": "online" });
    let source = fixtures("devices_revoke_during_load", devices.clone(), relay, None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Start a reload while the list is shown, then revoke d1 before the load answers.
    h.rt.update(|state, _| state.load_devices_settings());
    h.settle();
    let mut load_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        if let mahcode_app::model::settings::types::Command::LoadDevicesSettings { seq } =
            cmd.command
        {
            load_seq = Some(seq);
        }
    }
    let load_seq = load_seq.expect("devices load command");

    h.rt.click("app-settings-devices-revoke-0");
    h.settle();
    h.rt.click("app-settings-devices-confirm-revoke-confirm");
    h.settle();
    let mut revoke_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        if let mahcode_app::model::settings::types::Command::RevokeRelayDevice { seq, .. } =
            cmd.command
        {
            revoke_seq = Some(seq);
        }
    }
    let revoke_seq = revoke_seq.expect("revoke command");

    // Deliver the stale load reply (both devices) and then the revoke reply.
    let stale_list: Vec<RelayDevice> = serde_json::from_value(devices).unwrap();
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::DevicesSettingsLoaded {
                seq: load_seq,
                devices: Ok(stale_list),
                relay: Ok(RelayStatus::default()),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::RelayDeviceRevoked {
                seq: revoke_seq,
                id: "d1".to_owned(),
                result: Ok(()),
            },
        });
        assert!(
            !state.app_settings.devices.loading,
            "devices page stayed in loading state after revoke during load"
        );
        let ids: Vec<&str> = state
            .app_settings
            .devices
            .devices
            .as_deref()
            .unwrap()
            .iter()
            .map(|d| d.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["d2"],
            "stale load reply brought back revoked device"
        );
    });
}
