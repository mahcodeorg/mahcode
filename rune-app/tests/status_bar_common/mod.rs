//! A window with the status bar on invented data, and the helpers the status bar tests share.
#![allow(dead_code, unused_imports)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::app_prefs::{HealthInfo, SettingsSection};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::settings::types::{
    RelayStatus, StampedCommand, UsageGroup, UsageHeadline, UsageOverview, UsageProviderItem,
    UsageWindow,
};
use mahcode_app::model::sidebar::types::{Project, UsageMode, Workspace, WorkspaceGitSummary};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::status_bar::{
    QUOTA_DANGER_AT, QUOTA_WARN_AT, QuotaTone, STATUS_BAR_ITEMS, display_fraction,
    format_quota_percent, is_item_visible, quota_tone, session_counts, toggle_item,
};
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage};
use mahcode_app::ui::{self, Request, State, preferences};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

pub const WIDE: (f32, f32) = (1200.0, 800.0);
pub const PHONE: (f32, f32) = (390.0, 800.0);

pub fn invented_usage() -> UsageOverview {
    UsageOverview {
        providers: vec![
            UsageProviderItem {
                id: "claude".into(),
                label: "Claude".into(),
                plan: Some("Max".into()),
                status: "ok".into(),
                message: None,
                fetched_at: Some("2026-12-30T00:00:00Z".into()),
                can_refresh: true,
                groups: vec![UsageGroup {
                    label: "All models".into(),
                    windows: vec![
                        UsageWindow {
                            id: "5h".into(),
                            label: "5-hour".into(),
                            used_fraction: 0.42,
                            resets_at: Some("2026-12-30T04:00:00Z".into()),
                            multiplier: None,
                        },
                        UsageWindow {
                            id: "weekly".into(),
                            label: "Weekly".into(),
                            used_fraction: 0.84,
                            resets_at: Some("2027-01-03T00:00:00Z".into()),
                            multiplier: None,
                        },
                    ],
                }],
                headline: Some(UsageHeadline {
                    group: "All models".into(),
                    window_id: "weekly".into(),
                }),
            },
            UsageProviderItem {
                id: "codex".into(),
                label: "Codex".into(),
                plan: Some("Plus".into()),
                status: "ok".into(),
                message: None,
                fetched_at: Some("2026-12-30T00:00:00Z".into()),
                can_refresh: true,
                groups: vec![UsageGroup {
                    label: "All models".into(),
                    windows: vec![UsageWindow {
                        id: "5h".into(),
                        label: "5-hour".into(),
                        used_fraction: 0.96,
                        resets_at: Some("2026-12-30T02:00:00Z".into()),
                        multiplier: None,
                    }],
                }],
                headline: Some(UsageHeadline {
                    group: "All models".into(),
                    window_id: "5h".into(),
                }),
            },
            UsageProviderItem {
                id: "antigravity".into(),
                label: "Antigravity".into(),
                plan: None,
                status: "refresh_failed".into(),
                message: Some("Token expired".into()),
                fetched_at: None,
                can_refresh: true,
                groups: Vec::new(),
                headline: None,
            },
        ],
    }
}

/// `GET /api/usage` as the fixture folder answers it, so a read in a test gets the same data.
pub fn usage_json() -> serde_json::Value {
    let win = |id: &str, label: &str, f: f64, r: &str| json!({"id": id, "label": label, "used_fraction": f, "resets_at": r});
    json!({"providers": [
        {"id": "claude", "label": "Claude", "plan": "Max", "status": "ok", "can_refresh": true,
         "fetched_at": "2026-12-30T00:00:00Z",
         "groups": [{"label": "All models", "windows": [
            win("5h", "5-hour", 0.42, "2026-12-30T04:00:00Z"),
            win("weekly", "Weekly", 0.84, "2027-01-03T00:00:00Z")]}],
         "headline": {"group": "All models", "window_id": "weekly"}},
        {"id": "codex", "label": "Codex", "plan": "Plus", "status": "ok", "can_refresh": true,
         "fetched_at": "2026-12-30T00:00:00Z",
         "groups": [{"label": "All models", "windows": [win("5h", "5-hour", 0.96, "2026-12-30T02:00:00Z")]}],
         "headline": {"group": "All models", "window_id": "5h"}},
        {"id": "antigravity", "label": "Antigravity", "status": "refresh_failed",
         "message": "Token expired", "can_refresh": true, "groups": []}
    ]})
}

pub fn fixtures(name: &str, ui_state: Option<serde_json::Value>) -> Source {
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
    std::fs::write(dir.join("usage.json"), usage_json().to_string()).unwrap();
    if let Some(ui) = ui_state {
        std::fs::write(dir.join("ui-state.json"), ui.to_string()).unwrap();
    }
    Source::Fixtures(dir)
}

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub pref_rx: Receiver<StampedCommand>,
    pub source: Source,
}

impl Harness {
    pub fn new(name: &str, size: (f32, f32), ui_state: Option<serde_json::Value>) -> Self {
        let source = fixtures(name, ui_state);
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new("Local".into(), send);
        state.online = true;
        state.app_settings.usage_overview = Some(invented_usage());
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
        };
        h.rt.update(|s, _| {
            s.health = Some(HealthInfo {
                version: "0.9.1".into(),
                os: "macos".into(),
            });
            s.status_bar.relay = Some(RelayStatus {
                state: "online".into(),
                relay_url: Some("https://relay.example".into()),
                machine_name: Some("dev-mac".into()),
                last_error: None,
            });
            s.sidebar.store.projects = vec![Project {
                id: "p1".into(),
                name: "mahcode".into(),
                path: "/tmp/mahcode".into(),
                ..Default::default()
            }];
            s.sidebar.store.workspaces.insert(
                "p1".into(),
                vec![Workspace {
                    id: "w1".into(),
                    project_id: "p1".into(),
                    name: "main".into(),
                    git: Some(WorkspaceGitSummary {
                        branch: Some("feat/status-bar".into()),
                        ahead: 2,
                        behind: 1,
                        dirty_files: 3,
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
            );
            s.sidebar.store.ui_state.active_workspace_id = Some("w1".into());
        });
        h.serve();
        h
    }

    pub fn settle(&mut self) {
        for _ in 0..6 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn serve(&mut self) {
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

    pub fn click(&mut self, key: &str) {
        let (rect, _) = self
            .rt
            .presented(key)
            .unwrap_or_else(|| panic!("expected clickable key '{key}'"));
        let (cx, cy) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        self.rt.pointer_move(cx, cy);
        self.rt.pointer_down(cx, cy);
        self.rt.pointer_up(cx, cy);
        self.serve();
    }
}
