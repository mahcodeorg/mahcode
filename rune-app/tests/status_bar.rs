//! Tests for status bar, usage strip, usage popover/detail/history, quota thresholds,
//! General settings status-bar toggles, and live updates.

mod status_bar_common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::types::UsageMode;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::status_bar::{
    QUOTA_DANGER_AT, QUOTA_WARN_AT, QuotaTone, STATUS_BAR_ITEMS, display_fraction,
    format_quota_percent, is_item_visible, quota_tone, session_counts, toggle_item,
};
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage};
use serde_json::json;
use status_bar_common::*;

#[test]
fn quota_thresholds_and_percent_formatting_match_web() {
    assert!((QUOTA_WARN_AT - 0.8).abs() < f64::EPSILON);
    assert!((QUOTA_DANGER_AT - 0.95).abs() < f64::EPSILON);

    assert_eq!(quota_tone(0.79), QuotaTone::Ok);
    assert_eq!(quota_tone(0.80), QuotaTone::Warn);
    assert_eq!(quota_tone(0.949), QuotaTone::Warn);
    assert_eq!(quota_tone(0.95), QuotaTone::Danger);

    assert_eq!(format_quota_percent(0.824), "82%");
    assert_eq!(format_quota_percent(1.4), "100%");
    assert_eq!(format_quota_percent(-1.0), "0%");

    assert!((display_fraction(0.8, UsageMode::Used) - 0.8).abs() < 1e-6);
    assert!((display_fraction(0.8, UsageMode::Left) - 0.2).abs() < 1e-6);
}

#[test]
fn status_bar_item_visibility_toggles_and_ignores_unknown() {
    assert!(is_item_visible(&[], "quota"));
    let hidden = toggle_item(&[], "quota");
    assert_eq!(hidden, vec!["quota".to_owned()]);
    assert!(!is_item_visible(&hidden, "quota"));
    assert!(is_item_visible(&hidden, "relay"));
    assert_eq!(toggle_item(&hidden, "quota"), Vec::<String>::new());

    assert_eq!(
        toggle_item(&["bogus".to_owned()], "nope"),
        Vec::<String>::new()
    );
    assert_eq!(STATUS_BAR_ITEMS.len(), 7);
}

#[test]
fn session_counts_skips_subagents_and_separates_attention() {
    let sessions = vec![
        Session {
            id: "s1".into(),
            status: "running".into(),
            ..Default::default()
        },
        Session {
            id: "s2".into(),
            status: "running".into(),
            attention: Some(json!({"kind": "permission"})),
            ..Default::default()
        },
        Session {
            id: "sub1".into(),
            parent_session_id: Some("s1".into()),
            status: "running".into(),
            ..Default::default()
        },
    ];
    assert_eq!(session_counts(&sessions), (1, 1));
}

#[test]
fn status_bar_renders_on_desktop_hides_below_900_and_respects_item_visibility() {
    let mut h = Harness::new("status_bar_desktop", WIDE, None);
    // It lies along the bottom edge of the window, over the room the window keeps for it.
    let (bar, _) = h.rt.presented("status-bar").unwrap();
    assert_eq!(bar, [0.0, WIDE.1 - 24.0, WIDE.0, 24.0]);
    assert!(h.rt.presented("status-bar-host").is_some());
    assert!(h.rt.presented("status-bar-usage-strip").is_some());
    // The refresh button is part of the strip: the popover and the hover zone include it.
    let (strip, _) = h.rt.presented("status-bar-usage-strip").unwrap();
    let (refresh, _) = h.rt.presented("status-bar-usage-refresh-all").unwrap();
    assert!(
        refresh[0] >= strip[0] && refresh[0] + refresh[2] <= strip[0] + strip[2] + 0.5,
        "refresh {refresh:?} outside strip {strip:?}"
    );
    // At rest the bar asks for no frames and no wake-ups (the web does not poll either).
    assert!(h.rt.wake_deadline().is_none(), "status bar must not poll");
    assert!(!h.rt.animating());
    assert!(h.rt.presented("status-bar-relay").is_some());
    assert!(h.rt.presented("status-bar-branch").is_some());
    assert!(h.rt.presented("status-bar-version").is_some());

    // Hide relay and branch via General settings.
    h.rt.update(|s, _| s.open_app_settings(Some(SettingsSection::General)));
    h.serve();
    assert!(h.rt.presented("app-settings-status-bar-visible").is_some());
    // The last rows lie below the fold.
    h.rt.wheel(700.0, 450.0, -600.0);
    h.settle();
    h.click("app-settings-status-bar-item-relay");
    h.click("app-settings-status-bar-item-branch");
    assert!(h.rt.presented("status-bar-relay").is_none());
    assert!(h.rt.presented("status-bar-branch").is_none());

    // Hide the entire status bar.
    h.click("app-settings-status-bar-visible");
    assert!(h.rt.presented("status-bar").is_none());

    // Phone (< 900 px) never shows the status bar even when status_bar_visible is true.
    let p = Harness::new("status_bar_phone", PHONE, None);
    assert!(p.rt.presented("status-bar").is_none());
}

#[test]
fn usage_popover_and_history_open_close_with_fixture_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    // Serve exactly one request, with a hard deadline: never wait on accept/read forever.
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(std::time::Duration::from_millis(20));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.starts_with("GET /api/usage/history") {
                json!({
                    "points": [
                        { "t": "2026-12-28T00:00:00Z", "used_fraction": 0.25 },
                        { "t": "2026-12-29T12:00:00Z", "used_fraction": 0.84 }
                    ]
                })
                .to_string()
            } else {
                "{}".to_owned()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            return;
        }
    });

    // Verify HTTP route client directly against fixture server.
    let source = Source::Daemon(mahcode_app::model::api::Client::new(&format!(
        "http://{addr}"
    )));
    let hist = mahcode_app::model::settings::api::load_usage_history(
        &source,
        "claude",
        "weekly",
        Some("2026-12-23T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(hist.points.len(), 2);

    let mut h = Harness::new("status_bar_popover", WIDE, None);
    h.click("status-bar-usage-strip");
    assert!(h.rt.presented("status-bar-usage-popover").is_some());
    // As in the web the detail card is not there until a row is hovered or pressed.
    assert!(h.rt.presented("usage-detail-card-claude").is_none());
    assert!(h.rt.presented("usage-detail-card-codex").is_none());

    // A press on a row shows its card; it sits beside the popover, not inside it.
    h.click("usage-popover-row-codex");
    assert!(h.rt.presented("usage-detail-card-codex").is_some());
    let (pop, _) = h.rt.presented("status-bar-usage-popover").unwrap();
    let (card, _) = h.rt.presented("usage-detail-card-codex").unwrap();
    assert!(
        card[0] >= pop[0] + pop[2] || card[0] + card[2] <= pop[0],
        "card {card:?} overlaps popover {pop:?}"
    );
    // The popover hangs from the right end of the strip.
    let (strip, _) = h.rt.presented("status-bar-usage-strip").unwrap();
    assert!(
        (pop[0] + pop[2] - (strip[0] + strip[2])).abs() < 2.0,
        "popover {pop:?} not lined up with strip {strip:?}"
    );
    // Pressing inside the card does not close the popover.
    h.click("usage-detail-mode-toggle");
    assert!(h.rt.presented("status-bar-usage-popover").is_some());

    // Open Usage history dialog and close it.
    h.click("usage-popover-open-history");
    assert!(h.rt.presented("status-bar-usage-popover").is_none());
    assert!(h.rt.presented("status-bar-usage-history-dialog").is_some());

    h.click("usage-history-close");
    assert!(h.rt.presented("status-bar-usage-history-dialog").is_none());

    drop(source);
    assert!(server.join().is_ok());
}

#[test]
fn live_process_events_show_and_hide_the_processes_item() {
    let mut h = Harness::new("status_bar_live_proc", WIDE, None);
    assert!(h.rt.presented("status-bar-processes").is_none());

    h.rt.update(|s, _| {
        let changed = s.live_changed(Incoming::Messages(vec![ServerMessage::Event(
            Event::ProcessStarted {
                session_id: "s1".into(),
                process: BackgroundProcessWire {
                    id: "proc-1".into(),
                    session_id: "s1".into(),
                    status: "running".into(),
                    ..Default::default()
                },
            },
        )]));
        assert!(changed);
    });
    h.settle();
    assert!(h.rt.presented("status-bar-processes").is_some());

    h.rt.update(|s, _| {
        let changed = s.live_changed(Incoming::Messages(vec![ServerMessage::Event(
            Event::ProcessFinished {
                session_id: "s1".into(),
                process: BackgroundProcessWire {
                    id: "proc-1".into(),
                    session_id: "s1".into(),
                    status: "completed".into(),
                    ..Default::default()
                },
            },
        )]));
        assert!(changed);
    });
    h.settle();
    assert!(h.rt.presented("status-bar-processes").is_none());
}
