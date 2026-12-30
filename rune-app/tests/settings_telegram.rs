//! Tests for the Telegram settings page: states, exact HTTP payloads, failed load + retry,
//! confirm-before-destructive actions, late reply after server switch, and 390 px phone layout.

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
use mahcode_app::model::settings::telegram::{TelegramPersonalAction, TelegramSystemAction};
use mahcode_app::model::settings::types::{Command, Reply, StampedCommand, StampedReply};
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

fn fixtures(
    name: &str,
    sys_json: serde_json::Value,
    per_json: serde_json::Value,
    speech_json: Option<serde_json::Value>,
    sys_error: Option<&str>,
) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bots.json"), "[]").unwrap();
    std::fs::write(dir.join("sessions.json"), "[]").unwrap();
    std::fs::write(dir.join("telegram_system.json"), sys_json.to_string()).unwrap();
    std::fs::write(dir.join("telegram.json"), per_json.to_string()).unwrap();
    if let Some(speech) = speech_json {
        std::fs::write(dir.join("speech.json"), speech.to_string()).unwrap();
    }
    if let Some(err) = sys_error {
        std::fs::write(dir.join("telegram_system.error"), err).unwrap();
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
        state.open_app_settings(Some(SettingsSection::Telegram));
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
fn telegram_renders_linked_personal_and_voice_on_wide_and_phone() {
    let sys = json!({
        "state": "linked",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "My Mahcode", "username": "my_mahcode_bot" },
        "accounts": [{ "user_id": "7", "name": "Ada", "username": "ada", "linked_at": 1700000000 }],
        "link": null,
        "error": null
    });
    let per = json!({
        "state": "connected",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "Personal Bot", "username": "personal_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null,
        "bots": [
            {
                "bot_id": "b1",
                "name": "Alice",
                "icon": "avatar:201",
                "color": "#5b8def",
                "paired": { "name": "Bob", "username": "bob", "linked_at": 1700000000 },
                "invite": null
            },
            {
                "bot_id": "b2",
                "name": "Helper",
                "icon": "avatar:202",
                "color": "#34c759",
                "paired": null,
                "invite": { "url": "https://t.me/personal_mahcode_bot?start=tok", "expires_at": 1700086400, "qr": ["101", "010", "101"] }
            }
        ]
    });
    for (size, dark, font_size) in [
        (WIDE, true, FontSizePref::Default),
        (PHONE, false, FontSizePref::Default),
        (PHONE, true, FontSizePref::Large),
    ] {
        let source = fixtures(
            &format!("tg_render_{}_{dark}_{font_size:?}", size.0),
            sys.clone(),
            per.clone(),
            Some(json!({ "state": "off" })),
            None,
        );
        let h = Harness::new(source, size, dark, font_size);
        assert!(h.rt.presented("app-settings-tg-sys-enabled").is_some());
        assert!(h.rt.presented("app-settings-tg-sys-test").is_some());
        assert!(h.rt.presented("app-settings-tg-sys-unlink-0").is_some());
        assert!(h.rt.presented("app-settings-tg-sys-disconnect").is_some());
        assert!(h.rt.presented("app-settings-tg-bot-b1").is_some());
        assert!(h.rt.presented("app-settings-tg-bot-b2").is_some());
        assert!(h.rt.presented("app-settings-tg-voice-setup").is_some());
        assert!(!h.rt.has_layer_effects_in_chunks());
        if size == PHONE {
            for key in [
                "app-settings-page-Telegram",
                "app-settings-tg-bot-b2",
                "app-settings-tg-invite-qr-b2",
                "app-settings-tg-copy-b2",
                "app-settings-tg-open-invite-b2",
            ] {
                let (rect, _) = h.rt.presented(key).expect("telegram key presented");
                assert!(
                    rect[0] + rect[2] <= PHONE.0 + 0.5,
                    "{key} right edge {} exceeds 390",
                    rect[0] + rect[2]
                );
            }
        }
    }
}

#[test]
fn telegram_failed_load_shows_retry_and_blocks_actions() {
    let source = fixtures(
        "tg_err",
        json!({}),
        json!({}),
        None,
        Some("daemon unreachable"),
    );
    let mut h = Harness::new(source.clone(), WIDE, true, FontSizePref::Default);
    assert!(h.rt.presented("app-settings-tg-sys-error").is_some());
    assert!(h.rt.presented("app-settings-tg-sys-retry").is_some());
    assert!(h.rt.presented("app-settings-tg-sys-enabled").is_none());

    // Remove the error file and press Retry.
    if let Source::Fixtures(dir) = &source {
        std::fs::remove_file(dir.join("telegram_system.error")).unwrap();
        std::fs::write(
            dir.join("telegram_system.json"),
            json!({
                "state": "not_connected",
                "enabled": false,
                "can_manage": true,
                "bot": null,
                "accounts": [],
                "link": null,
                "error": null
            })
            .to_string(),
        )
        .unwrap();
    }
    h.rt.click("app-settings-tg-sys-retry");
    h.serve();
    assert!(h.rt.presented("app-settings-tg-sys-error").is_none());
    assert!(h.rt.presented("app-settings-tg-sys-token-input").is_some());
}

#[test]
fn telegram_actions_send_exact_http_bodies_and_ask_before_destructive() {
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
            if path.starts_with("/api/v1/telegram") {
                seen_clone
                    .lock()
                    .unwrap()
                    .push((method.clone(), path.clone(), body_str));
            }

            let reply_json = if path.starts_with("/api/v1/telegram/personal") {
                json!({
                    "state": "not_connected",
                    "enabled": false,
                    "can_manage": true,
                    "bot": null,
                    "accounts": [],
                    "link": null,
                    "error": null,
                    "bots": []
                })
                .to_string()
            } else if path == "/api/v1/speech-recognition" {
                json!({ "state": "ready" }).to_string()
            } else if path == "/api/v1/telegram/disconnect" {
                json!({
                    "state": "not_connected",
                    "enabled": false,
                    "can_manage": true,
                    "bot": null,
                    "accounts": [],
                    "link": null,
                    "error": null
                })
                .to_string()
            } else if path.starts_with("/api/v1/telegram") {
                json!({
                    "state": "linked",
                    "enabled": true,
                    "can_manage": true,
                    "bot": { "name": "My Mahcode", "username": "my_mahcode_bot" },
                    "accounts": [{ "user_id": "7", "name": "Ada", "username": "ada", "linked_at": 0 }],
                    "link": null,
                    "error": null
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

    // Toggle enabled -> PUT /api/v1/telegram/enabled {"enabled":false}
    h.rt.click("app-settings-tg-sys-enabled");
    h.serve();

    // Send test message -> POST /api/v1/telegram/test
    h.rt.click("app-settings-tg-sys-test");
    h.serve();
    assert!(h.rt.presented("app-settings-tg-sys-notice").is_some());

    // Click Disconnect -> asks first, sends nothing until confirmed.
    let before_count = seen.lock().unwrap().len();
    h.rt.click("app-settings-tg-sys-disconnect");
    h.settle();
    assert!(
        h.rt.presented("app-settings-tg-confirm-disconnect-sys-confirm")
            .is_some()
    );
    assert_eq!(seen.lock().unwrap().len(), before_count);

    // Cancel -> sends nothing.
    h.rt.click("app-settings-tg-confirm-disconnect-sys-cancel");
    h.settle();
    assert!(
        h.rt.find("app-settings-tg-confirm-disconnect-sys-confirm")
            .is_none()
    );
    assert_eq!(seen.lock().unwrap().len(), before_count);

    // Confirm -> POST /api/v1/telegram/disconnect
    h.rt.click("app-settings-tg-sys-disconnect");
    h.settle();
    h.rt.click("app-settings-tg-confirm-disconnect-sys-confirm");
    h.serve();

    // Connect -> POST /api/v1/telegram/connect {"token":"123:ABC"}
    h.rt.update(|state, _| {
        state.app_settings.telegram.system_token.text = "123:ABC".to_owned();
    });
    h.rt.click("app-settings-tg-sys-connect-btn");
    h.serve();

    drop(h);
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    let calls = seen.lock().unwrap();
    assert!(calls.iter().any(|(m, p, b)| {
        m == "PUT" && p == "/api/v1/telegram/enabled" && b == r#"{"enabled":false}"#
    }));
    assert!(
        calls
            .iter()
            .any(|(m, p, _)| m == "POST" && p == "/api/v1/telegram/test")
    );
    assert!(
        calls
            .iter()
            .any(|(m, p, _)| m == "POST" && p == "/api/v1/telegram/disconnect")
    );
    assert!(calls.iter().any(|(m, p, b)| {
        m == "POST" && p == "/api/v1/telegram/connect" && b == r#"{"token":"123:ABC"}"#
    }));
    let _ = (
        TelegramSystemAction::RenewCode,
        TelegramPersonalAction::Disconnect,
        Command::LoadTelegramSystem { seq: 0 },
    );
}

#[test]
fn telegram_late_reply_ignored_after_section_switch_or_stale_seq() {
    let source = fixtures(
        "tg_stale",
        json!({ "state": "not_connected", "enabled": false, "can_manage": true, "bot": null, "accounts": [], "link": null, "error": null }),
        json!({ "state": "not_connected", "enabled": false, "can_manage": true, "bots": [] }),
        None,
        None,
    );
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);
    let mut stale_seq = 0u64;
    h.rt.update(|state, _| {
        stale_seq = state.app_settings.telegram.system_seq;
        state.select_app_settings_section(SettingsSection::General);
    });
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemLoaded {
                seq: stale_seq,
                result: Ok(mahcode_app::model::settings::telegram::TelegramStatus {
                    state: "linked".to_owned(),
                    ..Default::default()
                }),
            },
        });
        // Must not overwrite with stale reply after switching section.
        assert_ne!(
            state
                .app_settings
                .telegram
                .system_status
                .as_ref()
                .map(|s| s.state.as_str()),
            Some("linked")
        );
    });
}

#[test]
fn telegram_leaving_mid_action_clears_busy_action_error_persists_and_server_switch_drops_reply() {
    let source = fixtures(
        "tg_fixes",
        json!({
            "state": "linked",
            "enabled": true,
            "can_manage": true,
            "bot": { "name": "Sys", "username": "sys_bot" },
            "accounts": [{ "user_id": "7", "name": "Ada", "username": "ada", "linked_at": 0 }],
            "link": null,
            "error": null
        }),
        json!({
            "state": "connected",
            "enabled": true,
            "can_manage": true,
            "bot": { "name": "Per", "username": "per_bot" },
            "bots": [{
                "bot_id": "b1",
                "name": "Alice",
                "icon": "avatar:201",
                "color": "#5b8def",
                "paired": { "name": "Bob", "username": "bob", "linked_at": 0 },
                "invite": null
            }]
        }),
        None,
        None,
    );
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Cancel on Unlink, Disconnect personal, Unpair -> sends nothing.
    for (btn, cancel_btn) in [
        (
            "app-settings-tg-sys-unlink-0",
            "app-settings-tg-confirm-unlink-sys-cancel",
        ),
        (
            "app-settings-tg-per-disconnect",
            "app-settings-tg-confirm-disconnect-per-cancel",
        ),
        (
            "app-settings-tg-unpair-b1",
            "app-settings-tg-confirm-unpair-per-cancel",
        ),
    ] {
        if h.rt.presented(btn).is_none() || h.rt.presented(btn).is_some_and(|(r, _)| r[1] > 600.0) {
            h.rt.wheel(500.0, 300.0, -600.0);
            h.settle();
        }
        h.rt.click(btn);
        h.settle();
        assert!(h.rt.find(cancel_btn).is_some());
        h.rt.click(cancel_btn);
        h.settle();
        assert!(h.rt.find(cancel_btn).is_none());
    }

    // Must-fix 2: action error stays visible after subsequent successful load/poll.
    h.rt.update(|state, _| {
        let seq = state.app_settings.telegram.system_seq.wrapping_add(1);
        state.app_settings.telegram.system_seq = seq;
        state.app_settings.telegram.system_busy = true;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemActed {
                seq,
                is_test: false,
                is_connect: false,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 403,
                    code: Some("relay_forbidden".to_owned()),
                    message: "relay forbidden".to_owned(),
                }),
            },
        });
        let refetch_seq = state.app_settings.telegram.system_seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemLoaded {
                seq: refetch_seq,
                result: Ok(mahcode_app::model::settings::telegram::TelegramStatus {
                    state: "linked".to_owned(),
                    ..Default::default()
                }),
            },
        });
        assert_eq!(
            state.app_settings.telegram.system_failure.as_deref(),
            Some("relay forbidden")
        );
    });

    // Must-fix 1: leaving mid-action clears busy; the old reply changes nothing.
    h.rt.update(|state, _| {
        state.app_settings.telegram.system_busy = true;
        state.app_settings.telegram.personal_busy = true;
        let old_seq = state.app_settings.telegram.system_seq;
        state.select_app_settings_section(SettingsSection::General);
        assert!(!state.app_settings.telegram.system_busy);
        assert!(!state.app_settings.telegram.personal_busy);
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemActed {
                seq: old_seq,
                is_test: true,
                is_connect: false,
                result: Ok(Default::default()),
            },
        });
        assert!(state.app_settings.telegram.system_notice.is_none());
        state.select_app_settings_section(SettingsSection::Telegram);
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
            .any(|c| matches!(c.command, Command::LoadTelegramSystem { .. }))
    );

    // Should-fix 6: personal reply without `bots` array (Ok(None)) is ignored.
    h.rt.update(|state, _| {
        state.select_app_settings_section(SettingsSection::Telegram);
        let seq = state.app_settings.telegram.personal_seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalLoaded {
                seq,
                result: Ok(None),
            },
        });
        assert_eq!(
            state
                .app_settings
                .telegram
                .personal_status
                .as_ref()
                .map(|s| s.bots.len()),
            Some(1)
        );
    });

    // Server switch bumps generation and drops late reply from old server.
    h.rt.update(|state, _| {
        let old_gen = state.generation;
        state.generation = state.generation.wrapping_add(1);
        state.app_settings = Default::default();
        state.apply_preferences(StampedReply {
            generation: old_gen,
            reply: Reply::TelegramSystemLoaded {
                seq: 0,
                result: Ok(mahcode_app::model::settings::telegram::TelegramStatus {
                    state: "linked".to_owned(),
                    ..Default::default()
                }),
            },
        });
        assert!(state.app_settings.telegram.system_status.is_none());
    });
}

#[test]
fn telegram_action_debug_redacts_token() {
    let sys = format!(
        "{:?}",
        TelegramSystemAction::Connect("secret-sys-token".to_owned())
    );
    let per = format!(
        "{:?}",
        TelegramPersonalAction::Connect("secret-per-token".to_owned())
    );
    assert!(!sys.contains("secret-sys-token"));
    assert!(!per.contains("secret-per-token"));
}

#[test]
fn telegram_token_form_fits_phone_at_large_text() {
    let off = json!({ "state": "not_connected", "enabled": false, "can_manage": true });
    let source = fixtures("tg_token_phone", off.clone(), off, None, None);
    let h = Harness::new(source, PHONE, true, FontSizePref::Large);
    for key in [
        "app-settings-tg-sys-token-input",
        "app-settings-tg-sys-connect-btn",
    ] {
        let (rect, _) = h.rt.presented(key).expect("token form presented");
        assert!(
            rect[0] + rect[2] <= PHONE.0 + 0.5,
            "{key} right edge {} exceeds 390",
            rect[0] + rect[2]
        );
    }
}

#[test]
fn telegram_every_action_sends_its_route_and_body() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<(String, String, String)>>> = Arc::default();
    let seen_clone = Arc::clone(&seen);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let bot = json!({ "name": "Sys", "username": "sys_bot" });
        let waiting = json!({
            "state": "connected", "enabled": true, "can_manage": true, "bot": bot,
            "accounts": [],
            "link": { "url": "https://t.me/sys_bot?start=a", "expires_at": 1700086400, "qr": [] }
        });
        let linked = json!({
            "state": "linked", "enabled": true, "can_manage": true, "bot": bot,
            "accounts": [{ "user_id": "7", "name": "Ada", "linked_at": 0 }]
        });
        let personal = json!({
            "state": "connected", "enabled": true, "can_manage": true,
            "bot": { "name": "Per", "username": "per_bot" },
            "bots": [
                { "bot_id": "b1", "name": "One",
                  "paired": { "name": "Bob", "linked_at": 0 } },
                { "bot_id": "b2", "name": "Two",
                  "invite": { "url": "https://t.me/per_bot?start=b", "expires_at": 1700086400, "qr": [] } },
                { "bot_id": "b3", "name": "Three" }
            ]
        });
        let off =
            json!({ "state": "not_connected", "enabled": false, "can_manage": true, "bots": [] });
        while !stop_clone.load(Ordering::Relaxed) {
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
            if method != "GET" && path.starts_with("/api/v1/telegram") {
                seen_clone.lock().unwrap().push((
                    method.clone(),
                    path.clone(),
                    String::from_utf8_lossy(&body).into_owned(),
                ));
            }
            let reply = if path == "/api/v1/telegram/personal/disconnect" {
                off.to_string()
            } else if path.starts_with("/api/v1/telegram/personal") {
                personal.to_string()
            } else if path == "/api/v1/telegram/status" {
                waiting.to_string()
            } else if path.starts_with("/api/v1/telegram") {
                linked.to_string()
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

    let mut h = Harness::new(
        Source::Daemon(Client::new(&url)),
        WIDE,
        true,
        FontSizePref::Default,
    );
    let press = |h: &mut Harness, key: &str| {
        if h.rt.presented(key).is_none() || h.rt.presented(key).is_some_and(|(r, _)| r[1] > 600.0) {
            h.rt.wheel(500.0, 300.0, -800.0);
            h.settle();
        }
        h.rt.click(key);
        h.serve();
    };

    press(&mut h, "app-settings-tg-sys-new-code");
    press(&mut h, "app-settings-tg-sys-unlink-0");
    press(&mut h, "app-settings-tg-confirm-unlink-sys-confirm");
    press(&mut h, "app-settings-tg-invite-b3");
    press(&mut h, "app-settings-tg-cancel-b2");
    press(&mut h, "app-settings-tg-unpair-b1");
    press(&mut h, "app-settings-tg-confirm-unpair-per-confirm");
    press(&mut h, "app-settings-tg-per-enabled");
    press(&mut h, "app-settings-tg-per-disconnect");
    press(&mut h, "app-settings-tg-confirm-disconnect-per-confirm");
    h.rt.update(|state, _| {
        state.app_settings.telegram.personal_token.text = "456:DEF".to_owned();
    });
    press(&mut h, "app-settings-tg-per-connect-btn");

    drop(h);
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    let call = |method: &str, path: &str, body: &str| {
        (
            method.to_owned(),
            format!("/api/v1/telegram/{path}"),
            body.to_owned(),
        )
    };
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            call("POST", "link-code", ""),
            call("DELETE", "links/7", ""),
            call("POST", "personal/bots/b3/invite", ""),
            call("DELETE", "personal/bots/b2/invite", ""),
            call("DELETE", "personal/bots/b1/pairing", ""),
            call("PUT", "personal/enabled", r#"{"enabled":false}"#),
            call("POST", "personal/disconnect", ""),
            call("POST", "personal/connect", r#"{"token":"456:DEF"}"#),
        ]
    );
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
fn telegram_action_during_load_does_not_stall_polling() {
    let sys = json!({
        "state": "linked",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "My Mahcode", "username": "my_mahcode_bot" },
        "accounts": [{ "user_id": "7", "name": "Ada", "username": "ada", "linked_at": 1700000000 }],
        "link": null,
        "error": null
    });
    let per = json!({
        "state": "connected",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "Personal Bot", "username": "personal_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null,
        "bots": []
    });
    let source = fixtures(
        "tg_action_during_load",
        sys.clone(),
        per.clone(),
        None,
        None,
    );
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Start a fresh load while the previous status is still visible.
    h.rt.update(|state, _| state.load_telegram_settings());
    h.settle();
    let mut sys_load_seq = None;
    let mut per_load_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::LoadTelegramSystem { seq } => sys_load_seq = Some(seq),
            Command::LoadTelegramPersonalGlobal { seq } => per_load_seq = Some(seq),
            _ => {}
        }
    }
    let sys_load_seq = sys_load_seq.expect("system load command");
    let per_load_seq = per_load_seq.expect("personal load command");

    // Fire system and personal actions before the loads reply.
    h.rt.click("app-settings-tg-sys-test");
    h.rt.wheel(500.0, 300.0, -800.0);
    h.settle();
    h.rt.click("app-settings-tg-per-enabled");
    h.settle();
    let mut sys_act_seq = None;
    let mut per_act_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::RunTelegramSystem { seq, .. } => sys_act_seq = Some(seq),
            Command::RunTelegramPersonalGlobal { seq, .. } => per_act_seq = Some(seq),
            _ => {}
        }
    }
    let sys_act_seq = sys_act_seq.expect("system action command");
    let per_act_seq = per_act_seq.expect("personal action command");

    // Deliver both the stale load replies and the action replies.
    let sys_parsed: mahcode_app::model::settings::telegram::TelegramStatus =
        serde_json::from_value(sys).unwrap();
    let per_parsed: mahcode_app::model::settings::types::PersonalTelegramStatus =
        serde_json::from_value(per).unwrap();
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemLoaded {
                seq: sys_load_seq,
                result: Ok(sys_parsed.clone()),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalLoaded {
                seq: per_load_seq,
                result: Ok(Some(per_parsed.clone())),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemActed {
                seq: sys_act_seq,
                is_test: false,
                is_connect: false,
                result: Ok(sys_parsed),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalActed {
                seq: per_act_seq,
                is_connect: false,
                result: Ok(Some(per_parsed)),
            },
        });
    });
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}

    // Advance the clock past the 10 s slow poll interval and verify both polls fire again.
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let mut polled_sys = false;
    let mut polled_per = false;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::LoadTelegramSystem { .. } => polled_sys = true,
            Command::LoadTelegramPersonalGlobal { .. } => polled_per = true,
            _ => {}
        }
    }
    assert!(
        polled_sys,
        "system polling stalled after action during load"
    );
    assert!(
        polled_per,
        "personal polling stalled after action during load"
    );
}

#[test]
fn telegram_pending_load_past_poll_deadline_does_not_spin_frames() {
    let sys = json!({
        "state": "linked",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "My Mahcode", "username": "my_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null
    });
    let per = json!({
        "state": "connected",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "Personal Bot", "username": "personal_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null,
        "bots": []
    });
    let source = fixtures("tg_no_spin", sys.clone(), per.clone(), None, None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Start a load (no spinner shown while existing status is displayed) and advance past the
    // 10 s poll deadline without replying.
    h.rt.update(|state, _| state.load_telegram_settings());
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let (anim, wake) = frames_asked_for(&mut h, 2.0);
    assert!(
        wake <= 2,
        "pending telegram load past poll deadline asked for wake={wake} anim={anim} frames in 2 s"
    );

    // Deliver the replies and verify polling resumes on the next interval.
    let sys_parsed: mahcode_app::model::settings::telegram::TelegramStatus =
        serde_json::from_value(sys).unwrap();
    let per_parsed: mahcode_app::model::settings::types::PersonalTelegramStatus =
        serde_json::from_value(per).unwrap();
    h.rt.update(|state, _| {
        let sys_seq = state.app_settings.telegram.system_seq;
        let per_seq = state.app_settings.telegram.personal_seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemLoaded {
                seq: sys_seq,
                result: Ok(sys_parsed),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalLoaded {
                seq: per_seq,
                result: Ok(Some(per_parsed)),
            },
        });
    });
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let mut polled_sys = false;
    let mut polled_per = false;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::LoadTelegramSystem { .. } => polled_sys = true,
            Command::LoadTelegramPersonalGlobal { .. } => polled_per = true,
            _ => {}
        }
    }
    assert!(polled_sys, "system polling did not resume after reply");
    assert!(polled_per, "personal polling did not resume after reply");
}

#[test]
fn telegram_tokens_stay_after_failed_connect_but_clear_on_leave() {
    let off_sys = json!({
        "state": "not_connected",
        "enabled": true,
        "can_manage": true,
        "bot": null,
        "accounts": [],
        "link": null,
        "error": null
    });
    let off_per = json!({
        "state": "not_connected",
        "enabled": true,
        "can_manage": true,
        "bot": null,
        "accounts": [],
        "link": null,
        "error": null,
        "bots": []
    });
    let source = fixtures("tg_token_clear", off_sys, off_per, None, None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    h.rt.update(|state, _| {
        state.app_settings.telegram.system_token.text = "123:SYS".to_owned();
        state.app_settings.telegram.personal_token.text = "456:PER".to_owned();
    });
    h.settle();
    h.rt.click("app-settings-tg-sys-connect-btn");
    h.rt.wheel(500.0, 300.0, -800.0);
    h.settle();
    h.rt.click("app-settings-tg-per-connect-btn");
    h.settle();

    let mut sys_seq = None;
    let mut per_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::RunTelegramSystem { seq, .. } => sys_seq = Some(seq),
            Command::RunTelegramPersonalGlobal { seq, .. } => per_seq = Some(seq),
            _ => {}
        }
    }
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemActed {
                seq: sys_seq.unwrap(),
                is_test: false,
                is_connect: true,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 400,
                    code: None,
                    message: "bad token".to_owned(),
                }),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalActed {
                seq: per_seq.unwrap(),
                is_connect: true,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 400,
                    code: None,
                    message: "bad token".to_owned(),
                }),
            },
        });
    });
    h.settle();
    h.rt.update(|state, _| {
        assert_eq!(state.app_settings.telegram.system_token.text, "123:SYS");
        assert_eq!(state.app_settings.telegram.personal_token.text, "456:PER");
        state.select_app_settings_section(SettingsSection::General);
        assert!(state.app_settings.telegram.system_token.text.is_empty());
        assert!(state.app_settings.telegram.personal_token.text.is_empty());
    });
}
