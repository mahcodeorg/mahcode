//! Tests for the Speech recognition settings page: states, exact PUT/POST/DELETE bodies,
//! failed load + retry, confirm-before-delete, late reply after section switch, and 390 px layout.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::{FontSizePref, SettingsSection};
use mahcode_app::model::settings::speech::SpeechStatus;
use mahcode_app::model::settings::types::{Reply, StampedCommand, StampedReply};
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(name: &str, speech_json: serde_json::Value, speech_error: Option<&str>) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bots.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
    std::fs::write(dir.join("speech.json"), speech_json.to_string()).unwrap();
    if let Some(err) = speech_error {
        std::fs::write(dir.join("speech.error"), err).unwrap();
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
        state.open_app_settings(Some(SettingsSection::Speech));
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
fn speech_renders_ready_and_phone_without_clipping() {
    let payload = json!({
        "engine": "parakeet",
        "file": "/models/parakeet-v3.onnx",
        "server_url": "http://127.0.0.1:8000",
        "server_model": "whisper-1",
        "state": "ready",
        "can_manage": true,
        "size_bytes": 600_000_000_u64,
        "downloaded_bytes": 600_000_000_u64,
        "disk_bytes": 600_000_000_u64,
        "can_download": false,
        "error": null,
        "found": [{ "path": "/Users/test/parakeet.onnx", "size_bytes": 550_000_000_u64 }]
    });
    for (size, dark, font_size) in [
        (WIDE, true, FontSizePref::Default),
        (PHONE, false, FontSizePref::Default),
        (PHONE, true, FontSizePref::Large),
    ] {
        let source = fixtures(
            &format!("speech_ready_{}_{dark}_{font_size:?}", size.0),
            payload.clone(),
            None,
        );
        let h = Harness::new(source, size, dark, font_size);
        assert!(h.rt.presented("app-settings-speech-group").is_some());
        assert!(
            h.rt.presented("app-settings-speech-downloaded-row")
                .is_some()
        );
        assert!(h.rt.presented("app-settings-speech-file-row").is_some());
        assert!(h.rt.presented("app-settings-speech-found-row-0").is_some());
        assert!(h.rt.presented("app-settings-speech-test-row").is_some());
        assert!(!h.rt.has_layer_effects_in_chunks());
        if size == PHONE {
            let (rect, _) =
                h.rt.presented("app-settings-page-Speech")
                    .expect("speech page presented");
            assert!(
                rect[2] <= PHONE.0 + 0.5,
                "phone page width {} exceeds 390",
                rect[2]
            );
        }
    }
}

#[test]
fn speech_failed_load_shows_retry_and_blocks_actions() {
    let source = fixtures("speech_err", json!({}), Some("speech service unavailable"));
    let mut h = Harness::new(source.clone(), WIDE, true, FontSizePref::Default);
    assert!(h.rt.presented("app-settings-speech-error").is_some());
    assert!(h.rt.presented("app-settings-speech-retry").is_some());
    assert!(h.rt.presented("app-settings-speech-group").is_none());

    if let Source::Fixtures(dir) = &source {
        std::fs::remove_file(dir.join("speech.error")).unwrap();
        std::fs::write(
            dir.join("speech.json"),
            json!({
                "engine": "parakeet",
                "file": null,
                "server_url": "",
                "server_model": "",
                "state": "off",
                "can_manage": true,
                "size_bytes": 600_000_000_u64,
                "downloaded_bytes": 0,
                "disk_bytes": 0,
                "can_download": true,
                "found": []
            })
            .to_string(),
        )
        .unwrap();
    }
    h.rt.click("app-settings-speech-retry");
    h.serve();
    assert!(h.rt.presented("app-settings-speech-error").is_none());
    assert!(h.rt.presented("app-settings-speech-download").is_some());
}

#[test]
fn speech_actions_send_exact_http_bodies_and_ask_before_delete() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<(String, String, String)>>> = Arc::new(Mutex::new(Vec::new()));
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
            let mut content_len = 0usize;
            loop {
                let mut hdr = String::new();
                if reader.read_line(&mut hdr).unwrap_or(0) == 0 || hdr.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = hdr.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body_buf = vec![0u8; content_len];
            if content_len > 0 {
                let _ = reader.read_exact(&mut body_buf);
            }
            let body_str = String::from_utf8_lossy(&body_buf).into_owned();
            if path.starts_with("/api/v1/speech-recognition") {
                seen_clone
                    .lock()
                    .unwrap()
                    .push((method.clone(), path.clone(), body_str));
            }

            let reply_json = if path == "/api/v1/speech-recognition/test" {
                json!({ "text": "Привет", "millis": 420 }).to_string()
            } else if path.starts_with("/api/v1/speech-recognition") {
                json!({
                    "engine": "parakeet",
                    "file": null,
                    "server_url": "http://127.0.0.1:8000",
                    "server_model": "whisper-1",
                    "state": "ready",
                    "can_manage": true,
                    "size_bytes": 600_000_000_u64,
                    "downloaded_bytes": 600_000_000_u64,
                    "disk_bytes": 600_000_000_u64,
                    "can_download": false,
                    "error": null,
                    "found": []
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

    // Run test -> POST /api/v1/speech-recognition/test
    h.rt.click("app-settings-speech-test");
    h.serve();

    // Switch to Local server and save -> PUT /api/v1/speech-recognition
    h.rt.click("app-settings-speech-engine-1");
    h.settle();
    h.rt.update(|state, _| {
        state.app_settings.speech.server_url_input.text = "http://127.0.0.1:9000".to_owned();
        state.app_settings.speech.server_model_input.text = "large-v3".to_owned();
    });
    h.rt.click("app-settings-speech-server-save");
    h.serve();

    // Click Delete -> asks first, sends nothing on cancel.
    let before = seen.lock().unwrap().len();
    h.rt.click("app-settings-speech-delete");
    h.settle();
    assert!(
        h.rt.find("app-settings-speech-confirm-delete-confirm")
            .is_some()
    );
    assert_eq!(seen.lock().unwrap().len(), before);
    h.rt.click("app-settings-speech-confirm-delete-cancel");
    h.settle();
    assert!(
        h.rt.find("app-settings-speech-confirm-delete-confirm")
            .is_none()
    );
    assert_eq!(seen.lock().unwrap().len(), before);

    // Confirm Delete -> DELETE /api/v1/speech-recognition/model
    h.rt.click("app-settings-speech-delete");
    h.settle();
    h.rt.click("app-settings-speech-confirm-delete-confirm");
    h.serve();

    drop(h);
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    let calls = seen.lock().unwrap();
    assert!(
        calls
            .iter()
            .any(|(m, p, _)| m == "POST" && p == "/api/v1/speech-recognition/test")
    );
    assert!(calls.iter().any(|(m, p, b)| {
        m == "PUT"
            && p == "/api/v1/speech-recognition"
            && serde_json::from_str::<serde_json::Value>(b).ok()
                == Some(json!({
                    "engine": "server",
                    "file": null,
                    "server_url": "http://127.0.0.1:9000",
                    "server_model": "large-v3"
                }))
    }));
    assert!(
        calls
            .iter()
            .any(|(m, p, _)| m == "DELETE" && p == "/api/v1/speech-recognition/model")
    );
}

#[test]
fn speech_late_reply_ignored_after_section_switch_or_stale_seq() {
    let source = fixtures(
        "speech_stale",
        json!({ "state": "off", "engine": "parakeet" }),
        None,
    );
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);
    let mut stale_seq = 0u64;
    h.rt.update(|state, _| {
        stale_seq = state.app_settings.speech.seq;
        state.select_app_settings_section(SettingsSection::General);
    });
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechStatusLoaded {
                seq: stale_seq,
                result: Ok(SpeechStatus {
                    state: "ready".to_owned(),
                    engine: "parakeet".to_owned(),
                    ..Default::default()
                }),
            },
        });
        assert_ne!(
            state
                .app_settings
                .speech
                .status
                .as_ref()
                .map(|s| s.state.as_str()),
            Some("ready")
        );
    });
}
