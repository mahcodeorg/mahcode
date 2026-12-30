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
use mahcode_app::model::settings::types::{Command, Reply, StampedCommand, StampedReply};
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
            for key in [
                "app-settings-page-Speech",
                "app-settings-speech-file-row",
                "app-settings-speech-path-form",
            ] {
                let (rect, _) = h.rt.presented(key).expect("speech key presented");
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
fn speech_renders_downloading_readonly_missing_and_failed_states() {
    let dl = json!({
        "engine": "parakeet",
        "state": "downloading",
        "can_manage": true,
        "size_bytes": 600_000_000_u64,
        "downloaded_bytes": 300_000_000_u64,
        "disk_bytes": 0,
        "can_download": false,
        "found": []
    });
    let h = Harness::new(
        fixtures("speech_dl", dl, None),
        PHONE,
        true,
        FontSizePref::Default,
    );
    assert!(
        h.rt.presented("app-settings-speech-downloading-row")
            .is_some()
    );
    assert!(h.rt.presented("app-settings-speech-cancel-dl").is_some());
    let (rect, _) =
        h.rt.presented("app-settings-speech-downloading-row")
            .unwrap();
    assert!(rect[2] <= PHONE.0 + 0.5);

    let ro = json!({
        "engine": "parakeet",
        "state": "off",
        "can_manage": false,
        "found": []
    });
    let h = Harness::new(
        fixtures("speech_ro", ro, None),
        WIDE,
        true,
        FontSizePref::Default,
    );
    assert!(h.rt.presented("app-settings-speech-readonly").is_some());
    assert!(
        h.rt.presented("app-settings-speech-engine-disabled")
            .is_some()
    );

    for (state, expected) in [
        ("missing", "The model file is missing."),
        ("failed", "The download failed."),
    ] {
        let h = Harness::new(
            fixtures(
                &format!("speech_{state}"),
                json!({ "engine": "parakeet", "state": state, "can_manage": true, "found": [] }),
                None,
            ),
            WIDE,
            true,
            FontSizePref::Default,
        );
        let texts: String =
            h.rt.elements()
                .into_iter()
                .filter_map(|e| e.text)
                .collect::<Vec<_>>()
                .join("\n");
        assert!(texts.contains(expected), "missing hint for {state}");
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

    // Run test -> POST /api/v1/speech-recognition/test and renders result
    h.rt.click("app-settings-speech-test");
    h.serve();
    let texts: String =
        h.rt.elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
    assert!(texts.contains("“Привет” in 0.4 s"));

    // Picking Local server alone sends no PUT.
    let before_pick = seen.lock().unwrap().len();
    h.rt.click("app-settings-speech-engine-1");
    h.settle();
    assert_eq!(seen.lock().unwrap().len(), before_pick);

    h.rt.update(|state, _| {
        state.app_settings.speech.server_url_dirty = true;
        state.app_settings.speech.server_url_input.text = "http://127.0.0.1:9000".to_owned();
        state.app_settings.speech.server_model_dirty = true;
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

#[test]
fn speech_leaving_mid_action_clears_busy_action_error_persists_and_stale_save_uses_latest_server() {
    let source = fixtures(
        "speech_fixes",
        json!({
            "engine": "server",
            "file": null,
            "server_url": "http://127.0.0.1:8000",
            "server_model": "whisper-1",
            "state": "ready",
            "can_manage": true,
            "found": []
        }),
        None,
    );
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Must-fix 3: poll updates untouched server_url/server_model; dirty field keeps user edit.
    h.rt.update(|state, _| {
        state.app_settings.speech.server_url_dirty = true;
        state.app_settings.speech.server_url_input.text = "http://127.0.0.1:9999".to_owned();
        let seq = state.app_settings.speech.seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechStatusLoaded {
                seq,
                result: Ok(SpeechStatus {
                    engine: "server".to_owned(),
                    server_url: "http://127.0.0.1:8001".to_owned(),
                    server_model: "whisper-2".to_owned(),
                    state: "ready".to_owned(),
                    can_manage: true,
                    ..Default::default()
                }),
            },
        });
        assert_eq!(
            state.app_settings.speech.server_url_input.text,
            "http://127.0.0.1:9999"
        );
        assert_eq!(
            state.app_settings.speech.server_model_input.text,
            "whisper-2"
        );
    });

    // Must-fix 2: action error persists across subsequent successful poll.
    h.rt.update(|state, _| {
        let seq = state.app_settings.speech.seq.wrapping_add(1);
        state.app_settings.speech.seq = seq;
        state.app_settings.speech.busy = true;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechActionFinished {
                seq,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 400,
                    code: None,
                    message: "bad server address".to_owned(),
                }),
            },
        });
        let poll_seq = state.app_settings.speech.seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechStatusLoaded {
                seq: poll_seq,
                result: Ok(SpeechStatus {
                    engine: "server".to_owned(),
                    state: "ready".to_owned(),
                    can_manage: true,
                    ..Default::default()
                }),
            },
        });
        assert_eq!(
            state.app_settings.speech.failure.as_deref(),
            Some("bad server address")
        );
    });

    // Must-fix 1 + Should-fix 4: leaving mid-action clears busy & drafts.
    h.rt.update(|state, _| {
        state.app_settings.speech.busy = true;
        state.app_settings.speech.engine_draft = Some("parakeet".to_owned());
        let old_seq = state.app_settings.speech.seq;
        state.select_app_settings_section(SettingsSection::General);
        assert!(!state.app_settings.speech.busy);
        assert!(state.app_settings.speech.engine_draft.is_none());
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechActionFinished {
                seq: old_seq,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "late".to_owned(),
                }),
            },
        });
        assert_ne!(state.app_settings.speech.failure.as_deref(), Some("late"));
        state.select_app_settings_section(SettingsSection::Speech);
    });

    // Polling resumes after coming back.
    h.serve();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..720 {
        h.rt.frame(1.0 / 60.0);
    }
    assert!(
        h.pref_rx
            .try_iter()
            .any(|c| matches!(c.command, Command::LoadSpeechStatus { .. }))
    );

    // Server switch bumps generation and drops late reply from old server.
    h.rt.update(|state, _| {
        let old_gen = state.generation;
        state.generation = state.generation.wrapping_add(1);
        state.app_settings = Default::default();
        state.apply_preferences(StampedReply {
            generation: old_gen,
            reply: Reply::SpeechStatusLoaded {
                seq: 0,
                result: Ok(SpeechStatus {
                    engine: "parakeet".to_owned(),
                    state: "ready".to_owned(),
                    ..Default::default()
                }),
            },
        });
        assert!(state.app_settings.speech.status.is_none());
    });
}

#[test]
fn speech_parakeet_saves_and_download_send_exact_bodies() {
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
            seen_clone.lock().unwrap().push((
                method,
                path,
                String::from_utf8_lossy(&body_buf).into_owned(),
            ));
            let body = r#"{"engine":"parakeet","file":null,"server_url":"","server_model":"","state":"off","can_manage":true,"found":[]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let source = Source::Daemon(Client::new(&format!("http://{addr}")));
    use mahcode_app::model::settings::speech::{SpeechAction, SpeechSettings, run_action};
    run_action(
        &source,
        SpeechAction::Save(SpeechSettings {
            engine: "parakeet".into(),
            file: Some("/models/found.onnx".into()),
            server_url: String::new(),
            server_model: String::new(),
        }),
    )
    .unwrap();
    run_action(
        &source,
        SpeechAction::Save(SpeechSettings {
            engine: "parakeet".into(),
            file: None,
            server_url: String::new(),
            server_model: String::new(),
        }),
    )
    .unwrap();
    run_action(&source, SpeechAction::Download).unwrap();

    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    let calls = seen.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, "PUT");
    assert_eq!(calls[0].1, "/api/v1/speech-recognition");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&calls[0].2).unwrap(),
        json!({"engine":"parakeet","file":"/models/found.onnx","server_url":"","server_model":""})
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&calls[1].2).unwrap(),
        json!({"engine":"parakeet","file":null,"server_url":"","server_model":""})
    );
    assert_eq!(
        calls[2],
        (
            "POST".into(),
            "/api/v1/speech-recognition/model".into(),
            "".into()
        )
    );
}

type SeenSpeechCalls = Arc<Mutex<Vec<(String, String, Option<serde_json::Value>)>>>;

/// A speech daemon that keeps what was saved and records every non-GET request.
fn speech_daemon(
    status: Arc<Mutex<serde_json::Value>>,
    seen: SeenSpeechCalls,
    stop: Arc<AtomicBool>,
) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let path = parts.next().unwrap_or_default().to_owned();
            let mut len = 0usize;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = header.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = reader.read_exact(&mut body);
            let body: Option<serde_json::Value> = serde_json::from_slice(&body).ok();
            let reply = if path.starts_with("/api/v1/speech-recognition") {
                let mut status = status.lock().unwrap();
                if method != "GET" {
                    seen.lock()
                        .unwrap()
                        .push((method.clone(), path.clone(), body.clone()));
                }
                if let Some(serde_json::Value::Object(saved)) = body {
                    for (k, v) in saved {
                        status[k] = v;
                    }
                }
                status.to_string()
            } else if path == "/api/bots" || path == "/api/sessions" {
                "[]".to_owned()
            } else {
                "{}".to_owned()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    (url, handle)
}

#[test]
fn speech_saves_send_exactly_the_chosen_change_and_latest_server_fields() {
    let status = Arc::new(Mutex::new(json!({
        "engine": "server",
        "file": "/models/own.bin",
        "server_url": "http://127.0.0.1:8000",
        "server_model": "whisper-1",
        "state": "ready",
        "can_manage": true,
        "disk_bytes": 600_000_000_u64,
        "found": [{ "path": "/models/found.bin", "size_bytes": 600_000_000_u64 }]
    })));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (url, handle) = speech_daemon(status.clone(), seen.clone(), stop.clone());
    let mut h = Harness::new(
        Source::Daemon(Client::new(&url)),
        WIDE,
        true,
        FontSizePref::Default,
    );

    // Another client changes the server; Save with untouched fields keeps its values.
    status.lock().unwrap()["server_url"] = json!("http://127.0.0.1:8001");
    status.lock().unwrap()["server_model"] = json!("whisper-2");
    h.rt.update(|state, _| state.load_speech_settings());
    h.serve();
    h.rt.click("app-settings-speech-server-save");
    h.serve();

    // Built-in engine, then each of the file choices.
    h.rt.click("app-settings-speech-engine-0");
    h.serve();
    h.rt.click("app-settings-speech-stop-file");
    h.serve();
    h.rt.click("app-settings-speech-found-0");
    h.serve();
    h.rt.click("app-settings-speech-use-dl");
    h.serve();
    h.rt.update(|state, _| {
        state.app_settings.speech.path_input.text = " /models/typed.bin ".to_owned();
    });
    h.settle();
    h.rt.click("app-settings-speech-use-path");
    h.serve();

    drop(h);
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    let put = |engine: &str, file: Option<&str>| {
        (
            "PUT".to_owned(),
            "/api/v1/speech-recognition".to_owned(),
            Some(json!({
                "engine": engine,
                "file": file,
                "server_url": "http://127.0.0.1:8001",
                "server_model": "whisper-2"
            })),
        )
    };
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            put("server", Some("/models/own.bin")),
            put("parakeet", Some("/models/own.bin")),
            put("parakeet", None),
            put("parakeet", Some("/models/found.bin")),
            put("parakeet", None),
            put("parakeet", Some("/models/typed.bin")),
        ]
    );
}

#[test]
fn speech_long_file_path_fits_phone_at_large_text() {
    let long =
        "/Volumes/Models/a/very/long/folder/name/that/cannot/fit/on/a/phone/parakeet-v3-int8.onnx";
    let source = fixtures(
        "speech_long_path",
        json!({
            "engine": "parakeet",
            "file": long,
            "state": "ready",
            "can_manage": true,
            "found": [{ "path": long, "size_bytes": 600_000_000_u64 }]
        }),
        None,
    );
    let h = Harness::new(source, PHONE, true, FontSizePref::Large);
    for key in [
        "app-settings-speech-stop-file",
        "app-settings-speech-found-0",
        "app-settings-speech-use-path",
    ] {
        let (rect, _) = h.rt.presented(key).expect("speech control presented");
        assert!(
            rect[0] + rect[2] <= PHONE.0 + 0.5,
            "{key} right edge {} exceeds 390",
            rect[0] + rect[2]
        );
    }
}

fn frames_asked_for(h: &mut Harness, secs: f64) -> (usize, usize) {
    let mut anim = 0;
    let mut wake = 0;
    let vsyncs = (secs * 60.0) as usize;
    for _ in 1..=vsyncs {
        let t = h.rt.clock() + 1.0 / 60.0;
        let a = h.rt.animating();
        let w = h.rt.wake_deadline().is_some_and(|d| d <= t + 1e-9);
        if a {
            anim += 1;
        }
        if w {
            wake += 1;
        }
        if a || w {
            h.rt.frame(1.0 / 60.0);
        } else {
            h.rt.frame(0.0);
        }
    }
    (anim, wake)
}

#[test]
fn speech_action_during_load_does_not_stall_polling() {
    let payload = json!({
        "engine": "parakeet",
        "file": "/models/parakeet-v3.onnx",
        "server_url": "http://127.0.0.1:8000",
        "server_model": "whisper-1",
        "state": "ready",
        "can_manage": true,
        "found": []
    });
    let source = fixtures("speech_action_during_load", payload.clone(), None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    h.rt.update(|state, _| state.load_speech_settings());
    h.settle();
    let mut load_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        if let Command::LoadSpeechStatus { seq } = cmd.command {
            load_seq = Some(seq);
        }
    }
    let load_seq = load_seq.expect("speech load command");

    h.rt.click("app-settings-speech-stop-file");
    h.settle();
    let mut act_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        if let Command::RunSpeechAction { seq, .. } = cmd.command {
            act_seq = Some(seq);
        }
    }
    let act_seq = act_seq.expect("speech action command");

    let parsed: SpeechStatus = serde_json::from_value(payload).unwrap();
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechStatusLoaded {
                seq: load_seq,
                result: Ok(parsed.clone()),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechActionFinished {
                seq: act_seq,
                result: Ok(parsed),
            },
        });
    });
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}

    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let mut polled = false;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        if matches!(cmd.command, Command::LoadSpeechStatus { .. }) {
            polled = true;
        }
    }
    assert!(polled, "speech polling stalled after action during load");
}

#[test]
fn speech_pending_load_past_poll_deadline_does_not_spin_frames() {
    let payload = json!({
        "engine": "parakeet",
        "file": "/models/parakeet-v3.onnx",
        "server_url": "http://127.0.0.1:8000",
        "server_model": "whisper-1",
        "state": "ready",
        "can_manage": true,
        "found": []
    });
    let source = fixtures("speech_no_spin", payload.clone(), None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    h.rt.update(|state, _| state.load_speech_settings());
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let (anim, wake) = frames_asked_for(&mut h, 2.0);
    assert!(
        wake <= 2,
        "pending speech load past poll deadline asked for wake={wake} anim={anim} frames in 2 s"
    );

    let parsed: SpeechStatus = serde_json::from_value(payload).unwrap();
    h.rt.update(|state, _| {
        let seq = state.app_settings.speech.seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::SpeechStatusLoaded {
                seq,
                result: Ok(parsed),
            },
        });
    });
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let mut polled = false;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        if matches!(cmd.command, Command::LoadSpeechStatus { .. }) {
            polled = true;
        }
    }
    assert!(polled, "speech polling did not resume after reply");
}
