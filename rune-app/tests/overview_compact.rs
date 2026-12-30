//! Tests for the compact bot overview layout and interactions.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::overview::api::{self, Want};
use mahcode_app::model::overview::worker::{Command, Message};
use mahcode_app::model::settings::types::{Reply, SettingsPage, StampedCommand, StampedReply};
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1500.0, 900.0);
const PHONE: (f32, f32) = (390.0, 760.0);

/// Baseline measured before changes (same dataset without quota, since `anthropic/` did not match
/// `Provider::of`): 838.00 px -> 606.00 px after changes (-27.7%). With `claude-code/` so quota
/// loads, the quota section adds 162.00 px (768.00 px total).
const EXPECTED_MAX_HEIGHT_WITH_QUOTA: f32 = 776.0;

fn fixtures(name: &str, long_names: bool, many_sessions: bool) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    let bot_name = if long_names {
        "Gardener with an extraordinarily long name that should truncate cleanly"
    } else {
        "Gardener"
    };
    let mailbox_file = if long_names {
        "docs/coordination/very/deeply/nested/MAILBOX_WITH_A_VERY_LONG_FILENAME.md"
    } else {
        "docs/coordination/MAILBOX.md"
    };
    let session_title = if long_names {
        "Water all the ferns, orchids, succulents, and seedlings across greenhouses A through Z"
    } else {
        "Water the ferns"
    };
    let server_name = if long_names {
        "greenhouse-telemetry-and-irrigation-control-server-very-long"
    } else {
        "weather"
    };
    write(
        "bots.json",
        json!([{
            "id": "b1",
            "session_id": "s1",
            "name": bot_name,
            "description": "Looks after the greenhouse and daily watering.",
            "icon": "avatar:201",
            "status": "idle",
            "selected_model": "claude-code/claude-sonnet-4-5",
            "context_tokens": 42000,
            "auto_compact_tokens": 120000,
            "auto_compact_on_idle": true,
            "context_enabled": true,
            "keep_recent_turns": 4
        }]),
    );
    write(
        "m_s1.json",
        json!([
            {"id": "m1", "role": "user", "content": "Hello", "created_at": "2026-12-29T20:00:00Z"},
            {"id": "m2", "role": "assistant", "content": "Hi!", "created_at": "2026-12-29T20:00:05Z"}
        ]),
    );
    write(
        "models.json",
        json!([{"id": "claude-code/claude-sonnet-4-5", "name": "Claude Sonnet 4.5"}]),
    );
    let mut sessions = vec![
        json!({
            "id": "run1",
            "owner_session_id": "s1",
            "title": session_title,
            "status": "running",
            "selected_model": "claude-code/claude-sonnet-4-5",
            "workspace": "/work/greenhouse",
            "updated_at": "2026-12-29T22:00:00Z"
        }),
        json!({
            "id": "done1",
            "owner_session_id": "s1",
            "title": "Prune the roses",
            "status": "completed",
            "selected_model": "claude-code/claude-sonnet-4-5",
            "workspace": "/work/greenhouse",
            "updated_at": "2026-12-29T21:00:00Z"
        }),
        json!({
            "id": "done2",
            "owner_session_id": "s1",
            "title": "Check soil moisture",
            "status": "completed",
            "selected_model": "claude-code/claude-sonnet-4-5",
            "workspace": "/work/greenhouse",
            "updated_at": "2026-12-29T20:00:00Z"
        }),
    ];
    if many_sessions {
        for i in 3..=6 {
            sessions.push(json!({
                "id": format!("done{i}"),
                "owner_session_id": "s1",
                "title": format!("Extra task {i}"),
                "status": "completed",
                "selected_model": "claude-code/claude-sonnet-4-5",
                "workspace": "/work/greenhouse",
                "updated_at": "2026-12-29T19:00:00Z"
            }));
        }
    }
    write("sessions.json", Value::Array(sessions));
    write(
        "automations_b1.json",
        json!({"automations": [
            {
                "id": "a1",
                "name": "Morning check",
                "prompt": "Check the greenhouse sensors and report anything dry.",
                "schedule": {"type": "cron", "expression": "0 8 * * *"},
                "schedule_description": "Every day at 08:00",
                "enabled": true,
                "next_run_at": "2026-12-30T08:00:00Z",
                "last_run": {"status": "succeeded", "started_at": "2026-12-29T08:00:00Z"},
                "target_bot_id": "b1"
            },
            {
                "id": "a2",
                "name": "Evening summary",
                "prompt": "Summarize today's watering and temperature logs.",
                "schedule": {"type": "cron", "expression": "0 20 * * *"},
                "schedule_description": "Every day at 20:00",
                "enabled": false,
                "next_run_at": "2026-12-30T20:00:00Z",
                "target_bot_id": "b1"
            }
        ]}),
    );
    write(
        "context_b1.json",
        json!({
            "enabled": true,
            "updated_at": 1_798_500_000_000_i64,
            "updating": false,
            "building": false,
            "pending_messages": 0,
            "items": [
                {"id": "c1", "text": "Keep humidity above 60%.", "status": "active"},
                {"id": "c2", "text": "Ferns dislike direct sun.", "status": "active"},
                {"id": "c3", "text": "Orchids get water weekly.", "status": "active"}
            ]
        }),
    );
    write(
        "mailbox_b1.json",
        json!({
            "mailbox": {
                "enabled": true,
                "file": mailbox_file,
                "branch": "main",
                "last_checked_at": 1_798_581_000_000_i64,
                "waiting": false,
                "checking": false,
                "last_change": {"author": "gardener-2", "at": 1_798_575_000_000_i64}
            }
        }),
    );
    write(
        "mcp_s1.json",
        json!([
            {"name": server_name, "source": "project", "status": "connected"},
            {"name": "sensors", "source": "project", "status": "connected"}
        ]),
    );
    write(
        "quota_claude.json",
        json!({
            "available": true,
            "stale": false,
            "fetchedAt": "2026-12-29T22:00:00Z",
            "groups": [{
                "displayName": "Claude Plan",
                "buckets": [
                    {
                        "displayName": "Session (5h)",
                        "window": "5h",
                        "remainingFraction": 0.65,
                        "resetTime": "2026-12-30T01:00:00Z"
                    },
                    {
                        "displayName": "Weekly (all models)",
                        "window": "7d",
                        "remainingFraction": 0.42,
                        "resetTime": "2027-01-03T00:00:00Z"
                    },
                    {
                        "displayName": "Weekly (Sonnet)",
                        "window": "7d",
                        "remainingFraction": 0.28,
                        "resetTime": "2027-01-03T00:00:00Z"
                    }
                ]
            }]
        }),
    );
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    commands: Receiver<Command>,
    prefs: Receiver<StampedCommand>,
    source: Source,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), long_names: bool, many_sessions: bool) -> Harness {
        let source = fixtures(name, long_names, many_sessions);
        let (send, requests) = mpsc::channel();
        let (command, commands) = mpsc::channel();
        let (pref_tx, prefs) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.online = true;
        state.overview.connect(command);
        state.preferences.connect(pref_tx);
        state
            .overview
            .store
            .apply(&Want::Sessions, api::fetch(&source, &Want::Sessions));
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut harness = Harness {
            rt,
            requests,
            commands,
            prefs,
            source,
        };
        harness.serve();
        if size.0 < 900.0 {
            // On a phone the bots are in the menu drawer.
            harness.click("menu");
        }
        harness.click("bot-b1");
        harness
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..5 {
            self.settle();
            for request in self.requests.try_iter().collect::<Vec<_>>() {
                if let Some(reply) = loader::fetch(&self.source, request) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
            for command in self.commands.try_iter().collect::<Vec<_>>() {
                match command {
                    Command::Fetch(want) => {
                        let result = api::fetch(&self.source, &want);
                        self.rt.update(|state, _| {
                            state.apply_overview(Message::Fetched(want, result));
                        });
                    }
                    Command::Act(_) | Command::Watch(_) => {}
                }
            }
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.serve();
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }
}

#[test]
fn overview_content_height_is_compact_with_quota_loaded() {
    let h = Harness::new("oc-height", WIDE, false, false);
    let schedules = h.rt.state.overview.store.schedules("b1");
    assert_eq!(schedules.data.map(|list| list.len()), Some(2));
    assert!(schedules.error.is_none());
    let content = h
        .rect("overview-content")
        .expect("overview-content present");
    let quota = h
        .rect("section-quota")
        .expect("quota section must be loaded");
    let without_quota = content[3] - quota[3];
    assert!(
        without_quota <= 838.0 * 0.75,
        "without quota expected <= {:.2} (baseline 838.00), got {without_quota:.2}",
        838.0 * 0.75
    );
    assert!(
        content[3] <= EXPECTED_MAX_HEIGHT_WITH_QUOTA,
        "with quota expected <= {EXPECTED_MAX_HEIGHT_WITH_QUOTA:.2}, got {:.2}",
        content[3]
    );
}

#[test]
fn schedules_row_opens_page_and_add_opens_editor_that_survives_load() {
    let mut h = Harness::new("oc-sched", WIDE, false, false);
    h.click("overview-schedules");
    let ses = h.rt.state.preferences.session.as_ref().expect("prefs open");
    assert_eq!(ses.page, SettingsPage::Schedules);
    assert!(ses.schedules.editor.is_none());

    h.rt.update(|s, _| s.close_preferences());
    h.serve();
    assert!(h.rt.state.preferences.session.is_none());

    h.click("overview-schedules-add");
    let ses = h.rt.state.preferences.session.as_ref().expect("prefs open");
    assert_eq!(ses.page, SettingsPage::Schedules);
    assert!(ses.schedules.editor.is_some(), "editor opened immediately");
    let generation = ses.generation;
    let _ = h.prefs.try_iter().count();

    // Schedules list arrives in the background; editor must stay open.
    h.rt.update(|s, _| {
        s.apply_preferences(StampedReply {
            generation,
            reply: Reply::SchedulesLoaded {
                bot_id: "b1".into(),
                result: Ok(Vec::new()),
            },
        });
    });
    h.settle();
    let ses = h.rt.state.preferences.session.as_ref().expect("still open");
    assert!(
        ses.schedules.editor.is_some(),
        "editor survived SchedulesLoaded"
    );
    assert!(h.rt.find("sched-ed").is_some(), "editor dialog visible");
}

#[test]
fn mailbox_row_opens_page_and_refresh_button_does_not() {
    let mut h = Harness::new("oc-mail", WIDE, false, false);
    h.click("mailbox-check");
    assert!(
        h.rt.state.preferences.session.is_none(),
        "refresh button must not open preferences"
    );

    h.click("overview-mailbox");
    let ses = h.rt.state.preferences.session.as_ref().expect("prefs open");
    assert_eq!(ses.page, SettingsPage::Mailbox);
}

#[test]
fn session_row_is_28_high_in_overview_and_two_lines_in_full_list() {
    let mut h = Harness::new("oc-sessions", WIDE, false, true);
    let row = h.rect("session-done1").expect("overview session row");
    assert!(
        (row[3] - 28.0).abs() <= 1.0,
        "overview session row should be 28 high, got {:.2}",
        row[3]
    );

    h.click("sessions-all");
    let full_row = h.rect("all-session-done1").expect("full list session row");
    assert!(
        full_row[3] > row[3] + 8.0,
        "full list row should keep two lines ({:.2} vs {:.2})",
        full_row[3],
        row[3]
    );
}

#[test]
fn nothing_overflows_card_on_phone_width_with_long_names() {
    let mut h = Harness::new("oc-phone", (PHONE.0, 900.0), true, false);
    h.click("overview-toggle");
    let card = h.rect("overview-b1").expect("phone overview page");
    let card_right = card[0] + card[2] + 0.5;
    for key in [
        "overview-content",
        "overview-profile",
        "section-context",
        "context-settings",
        "open-bot-context",
        "overview-schedules",
        "overview-schedules-add",
        "overview-mailbox",
        "mailbox-check",
        "section-sessions",
        "session-run1",
        "section-mcp",
        "section-quota",
        "claude-usage",
    ] {
        let r = h
            .rect(key)
            .unwrap_or_else(|| panic!("expected {key} to be visible (card={card:?})"));
        assert!(
            r[0] >= card[0] - 0.5 && r[0] + r[2] <= card_right,
            "{key} overflows phone card: {r:?} vs {card:?}"
        );
    }
}
