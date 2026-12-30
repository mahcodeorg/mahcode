//! Telemetry: the figures, the ring in the phone and desktop headers, the sheet and popover,
//! live events, and what a chat switch or reconnect does to them.

#[path = "frame_support/mod.rs"]
mod frame_support;

use std::cell::RefCell;
use std::rc::Rc;

use frame_support::Harness;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::telemetry::{
    CompactionSettings, Level, Source, Usage, context_view, group_digits, relative_time, threshold,
};
use mahcode_app::model::types::{Message, Role, TokenUsage};
use mahcode_app::model::wire::{self, Command};
use rune::{Key, TouchPhase};

const PHONE: (f32, f32) = (390.0, 844.0);
const DESKTOP: (f32, f32) = (1280.0, 800.0);

fn usage(input: u64, output: u64, window: u64) -> TokenUsage {
    TokenUsage {
        input_tokens: input,
        output_tokens: output,
        context_window: Some(window),
        ..TokenUsage::default()
    }
}

fn answer(id: &str, tokens: TokenUsage) -> Message {
    Message {
        id: id.to_owned(),
        role: Role::Assistant,
        content: "Watered.".to_owned(),
        created_at: "2026-03-01T11:00:00Z".to_owned(),
        token_usage: Some(tokens),
        ..Message::default()
    }
}

fn settings(limit: Option<u64>, cap: Option<u64>) -> CompactionSettings {
    CompactionSettings {
        context_limit: limit,
        session_model_context_window: cap,
        settings_valid: true,
        ..CompactionSettings::default()
    }
}

#[test]
fn the_figures_follow_the_web() {
    let t = threshold(Some(&settings(Some(300_000), Some(200_000))), None);
    assert_eq!((t.effective, t.source), (Some(200_000), Source::Capped));
    let t = threshold(None, Some(200_000));
    assert_eq!((t.effective, t.source), (Some(160_000), Source::Default));
    let invalid = CompactionSettings::default();
    assert_eq!(threshold(Some(&invalid), Some(10)).source, Source::Invalid);

    let view = context_view(Some(42_000), Some(200_000), None);
    assert_eq!(view.percent_label().as_deref(), Some("21.0%"));
    assert_eq!((view.percent(), view.level), (Some(21), Level::Ok));
    assert_eq!(
        context_view(Some(140_000), Some(200_000), None).level,
        Level::Warn
    );
    assert_eq!(
        context_view(Some(170_000), Some(200_000), None).level,
        Level::Over
    );
    // More than the window: no percentage, never nonsense.
    let over = context_view(Some(900), Some(100), None);
    assert_eq!((over.percent_label(), over.level), (None, Level::Over));
    let unknown = context_view(Some(900), None, None);
    assert!(!unknown.window_known && unknown.percent().is_none());
    assert_eq!(context_view(Some(0), Some(100), None).used, None);

    let mut checkpoint = answer("c", usage(9_000, 0, 0));
    checkpoint.role = Role::System;
    checkpoint.content = "[mahcode:bot-checkpoint] summary".to_owned();
    let all = Usage::of(&[answer("a", usage(1_000, 10, 200_000)), checkpoint]);
    assert_eq!(all.total.input_tokens, 1_000, "a checkpoint is not a turn");
    assert_eq!(all.last_input, Some(9_000), "but it resets the gauge");

    assert_eq!(group_digits(1_234_567), "1,234,567");
    let now = 1_772_359_200_000; // 2026-03-01T10:00:00Z
    assert_eq!(
        relative_time("2026-03-01T09:00:00Z", now).as_deref(),
        Some("1h ago")
    );
    assert_eq!(relative_time("", now), None);
}

fn event(h: &mut Harness, json: &str) {
    let message = wire::parse(json).expect("an event the app knows");
    h.rt.update(|s, _| s.live(Incoming::Messages(vec![message])));
    h.settle();
}

fn step(h: &mut Harness, session: &str, input: u64) {
    event(
        h,
        &format!(
            r#"{{"kind":"event","type":"step_progress","session_id":"{session}","step_index":0,
            "duration_ms":10,"token_usage":{{"input_tokens":{input},"output_tokens":5,
            "context_window":200000}}}}"#
        ),
    );
}

fn watchdog(h: &mut Harness, session: &str, enabled: bool, running: bool) {
    event(
        h,
        &format!(
            r#"{{"kind":"event","type":"watchdog_status","session_id":"{session}",
            "enabled":{enabled},"available":true,"frequency_seconds":60,"running":{running}}}"#
        ),
    );
}

/// The bot's chat, with one counted answer.
fn chat(name: &str, size: (f32, f32)) -> Harness {
    let mut h = Harness::new(name, size);
    if size.0 < 900.0 {
        h.tap("menu");
    }
    h.tap("bot-b1");
    h.serve();
    h.rt.update(|s, _| {
        let chat = s.chats.get_mut("s1").expect("the chat was read");
        chat.transcript
            .merge_latest(vec![answer("m99", usage(42_000, 1_200, 200_000))]);
    });
    h.rt.update(|s, _| s.online = true);
    h.settle();
    h
}

/// Serializes the commands the window sends.
fn wire_tap(h: &mut Harness) -> Rc<RefCell<Vec<Command>>> {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let keep = sent.clone();
    h.rt.update(|s, _| s.link = Some(Box::new(move |c| keep.borrow_mut().push(c))));
    sent
}

#[test]
fn a_phone_has_the_ring_at_the_far_right_and_opens_the_sheet() {
    let mut h = chat("tel_phone", PHONE);
    let ring = h.rect("telemetry-chip");
    let toggle = h.rect("overview-toggle");
    assert_eq!([ring[2], ring[3]], [44.0, 44.0]);
    assert!(
        ring[0] >= toggle[0] + toggle[2],
        "right of the overview button"
    );
    assert_eq!(h.text("telemetry-percent"), "21");

    h.tap("telemetry-chip");
    let sheet = h.rect("telemetry-sheet");
    assert!(sheet[1] > 0.0 && sheet[2] == PHONE.0);
    assert!(h.rt.find("telemetry-popover").is_none());
    let used_text: String = {
        let all = h.rt.elements();
        let parent = all
            .iter()
            .find(|e| e.key.as_deref() == Some("telemetry-used"))
            .expect("telemetry-used");
        let prefix = format!("{}/", parent.path);
        all.iter()
            .filter(|e| e.path.starts_with(&prefix))
            .filter_map(|e| e.text.as_deref())
            .collect()
    };
    assert_eq!(used_text, "42,000 / 200,000");
    assert_eq!(h.text("telemetry-share"), "21.0%");
    assert_eq!(h.text("telemetry-input"), "42,000");
    assert_eq!(h.text("telemetry-output"), "1,200");
    assert_eq!(h.text("telemetry-total"), "43,200");
    assert_eq!(h.text("telemetry-threshold"), "160,000");
    assert_eq!(
        h.text("telemetry-threshold-note"),
        "Auto-compacts at 160k (80% of window)"
    );
    assert_eq!(h.text("telemetry-subagents"), "none");

    h.click("telemetry-close");
    assert!(h.rt.find("telemetry-sheet").is_none(), "close button");
    h.tap("telemetry-chip");
    h.key(Key::Escape);
    assert!(h.rt.find("telemetry-sheet").is_none(), "Escape");
    h.tap("telemetry-chip");
    h.rt.touch(1, TouchPhase::Started, 195.0, 60.0, h.clock);
    h.rt.touch(1, TouchPhase::Ended, 195.0, 60.0, h.clock + 0.05);
    h.settle();
    assert!(
        h.rt.find("telemetry-sheet").is_none(),
        "tap on the dimmed chat"
    );
}

#[test]
fn a_wide_window_has_the_ring_in_the_header_bar_and_opens_a_popover() {
    let mut h = chat("tel_wide", DESKTOP);
    let ring = h.rect("telemetry-chip");
    let bar = h.rect("tab-strip");
    assert!(
        ring[0] + ring[2] > bar[0] + bar[2] - 20.0,
        "at the right end"
    );
    assert!(ring[1] >= bar[1] && ring[1] + ring[3] <= bar[1] + bar[3] + 0.5);
    assert_eq!(h.text("telemetry-percent"), "21%");

    h.click("telemetry-chip");
    let popover = h.rect("telemetry-popover");
    assert!(
        popover[1] >= ring[1] + ring[3],
        "under the ring: {popover:?}"
    );
    assert_eq!(popover[2], 340.0);
    assert!(h.rt.find("telemetry-sheet").is_none());
    h.key(Key::Escape);
    assert!(h.rt.find("telemetry-popover").is_none(), "Escape closes");
}

#[test]
fn live_events_move_the_ring_and_the_panel() {
    let mut h = chat("tel_live", PHONE);
    h.tap("telemetry-chip");
    assert_eq!(
        h.text("telemetry-status"),
        "off for this session".to_owned()
    );

    step(&mut h, "s1", 100_000);
    assert_eq!(h.text("telemetry-percent"), "50");
    assert_eq!(h.text("telemetry-input"), "142,000");

    watchdog(&mut h, "s1", true, true);
    assert!(h.shows("telemetry-eye"));
    assert_eq!(h.text("telemetry-frequency"), "every 60s");

    event(
        &mut h,
        r#"{"kind":"event","type":"project_compaction_settings","session_id":"s1",
        "model":null,"context_limit":90000,"session_model_context_window":200000,
        "custom_prompt":true,"settings_valid":true}"#,
    );
    assert_eq!(h.text("telemetry-threshold"), "90,000");
    assert_eq!(h.text("telemetry-configured"), "90,000");
    assert_eq!(h.text("telemetry-instructions"), "custom");

    event(
        &mut h,
        r#"{"kind":"event","type":"compaction_completed","session_id":"s1","tokens_after":10000}"#,
    );
    assert_eq!(h.text("telemetry-percent"), "5");

    // A reconnect forgets what was said; the daemon says it again for the watched chat.
    h.rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    h.settle();
    assert!(!h.state(|s| s.telemetry.knows("s1")));
}

#[test]
fn compact_and_watchdog_are_sent_and_compacting_locks_the_button() {
    let mut h = chat("tel_cmd", PHONE);
    let sent = wire_tap(&mut h);
    watchdog(&mut h, "s1", false, false);
    h.tap("telemetry-chip");
    h.click("telemetry-compact");
    h.click("telemetry-watchdog");
    assert!(
        sent.borrow()
            .iter()
            .any(|c| matches!(c, Command::Compact { session_id, .. } if session_id == "s1"))
    );
    assert!(sent.borrow().iter().any(|c| matches!(
        c,
        Command::SetWatchdogEnabled { session_id, enabled: true } if session_id == "s1"
    )));

    sent.borrow_mut().clear();
    h.rt.update(|s, _| s.bots[0].compacting = true);
    h.settle();
    h.click("telemetry-compact");
    assert!(sent.borrow().is_empty(), "disabled while compacting");
    assert!(h.text("telemetry-compact").contains("Compacting"));
}

#[test]
fn an_open_telemetry_sheet_settles_without_layers_or_frames() {
    let mut h = chat("tel_sheet_rest", PHONE);
    h.tap("telemetry-chip");
    h.settle();
    assert!(!h.rt.animating(), "sheet animation settled");
    assert!(h.rt.wake_deadline().is_none(), "no frames at rest");
    assert!(!h.rt.has_layer_effects_in_chunks(), "no layers at rest");
}

#[test]
fn telemetry_sheet_states_have_no_layers() {
    let mut h = chat("tel_sheet_states", PHONE);
    h.tap("telemetry-chip");
    h.settle();

    watchdog(&mut h, "s1", false, false);
    assert!(!h.rt.animating());
    assert!(
        h.rt.wake_deadline().is_none(),
        "no frames with watchdog off"
    );
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "no layers with watchdog off"
    );

    watchdog(&mut h, "s1", true, false);
    assert!(!h.rt.animating());
    assert!(h.rt.wake_deadline().is_none(), "no frames with watchdog on");
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "no layers with watchdog on"
    );

    h.rt.update(|s, _| s.bots[0].compacting = true);
    h.rt.frame(0.016);
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "no layers while compacting"
    );
}

#[test]
fn another_chats_events_and_a_chat_switch_leave_the_panel_alone() {
    let mut h = chat("tel_late", PHONE);
    step(&mut h, "s2", 150_000);
    watchdog(&mut h, "s2", true, false);
    assert_eq!(h.text("telemetry-percent"), "21", "not this chat's");
    assert!(!h.shows("telemetry-eye"));

    h.tap("telemetry-chip");
    h.rt.update(|s, _| s.select("b2"));
    h.serve();
    assert!(
        h.rt.find("telemetry-sheet").is_none(),
        "picking a chat closes it"
    );
    // A reply for the chat left behind changes nothing here.
    step(&mut h, "s1", 150_000);
    assert_eq!(h.text("telemetry-percent"), "–");
}

#[test]
fn the_ring_alone_is_repainted_and_nothing_asks_for_frames_at_rest() {
    let mut h = chat("tel_rest", PHONE);
    let ring = h.rect("telemetry-chip");
    step(&mut h, "s1", 60_000);
    let hints = h.rt.damage_hints().expect("damage hints reported");
    assert!(hints.full_reason.is_none(), "{:?}", hints.full_reason);
    let rects = hints.dirty_rects();
    assert!(
        !rects.is_empty(),
        "ring update produces bounded damage rects"
    );
    assert!(
        rects.iter().any(|r| {
            let [rx, ry, rw, rh] = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
            rx < ring[0] + ring[2]
                && rx + rw > ring[0]
                && ry < ring[1] + ring[3]
                && ry + rh > ring[1]
        }),
        "damage rects {rects:?} must include ring {ring:?}"
    );
    assert!(!h.rt.animating());
    assert!(h.rt.wake_deadline().is_none(), "no frames at rest");
    assert!(!h.rt.has_layer_effects_in_chunks(), "no layers");
}

#[test]
fn managed_and_standalone_sessions_show_ring_and_panel_on_phone_and_desktop() {
    for (name, size) in [("tel_sess_phone", PHONE), ("tel_sess_desk", DESKTOP)] {
        let mut h = Harness::new(name, size);
        h.rt.update(|s, _| {
            s.bots = vec![];
            s.apply_overview(mahcode_app::model::overview::worker::Message::Fetched(
                mahcode_app::model::overview::api::Want::Sessions,
                Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
                    mahcode_app::model::overview::types::Session {
                        id: "sess-1".to_owned(),
                        project_id: "p1".to_owned(),
                        title: Some("Standalone".to_owned()),
                        agent: "claude".to_owned(),
                        working_dir: Some("/work/greenhouse".to_owned()),
                        created_at: "2026-03-01T09:00:00Z".to_owned(),
                        ..Default::default()
                    },
                ])),
            ));
            s.models = vec![mahcode_app::model::types::Model {
                id: "anthropic/claude-sonnet-4".to_owned(),
                name: "Claude Sonnet 4".to_owned(),
                provider: "anthropic".to_owned(),
                context_window: Some(200_000),
                is_default: true,
                ..Default::default()
            }];
            s.online = true;
            s.open_managed("sess-1");
        });
        h.settle();
        h.rt.update(|s, _| {
            let chat = s.chats.entry("sess-1".to_owned()).or_default();
            chat.transcript
                .merge_latest(vec![answer("m1", usage(28_000, 800, 200_000))]);
        });
        h.settle();

        assert!(h.shows("telemetry-chip"), "{name}: ring visible in session");
        assert_eq!(
            h.text("telemetry-percent"),
            if size.0 < 900.0 { "14" } else { "14%" }
        );
        h.click("telemetry-chip");
        let panel_key = if size.0 < 900.0 {
            "telemetry-sheet"
        } else {
            "telemetry-popover"
        };
        assert!(h.rt.find(panel_key).is_some(), "{name}: {panel_key} opens");
        assert_eq!(h.text("telemetry-agent"), "claude");
        assert_eq!(h.text("telemetry-path"), "/work/greenhouse");
    }
}

#[test]
fn managed_session_to_bot_switch_closes_sheets_and_popover() {
    for (name, size, key) in [
        ("tel_m2b_phone", PHONE, "telemetry-sheet"),
        ("tel_m2b_desk", DESKTOP, "telemetry-popover"),
    ] {
        let mut h = chat(name, size);
        h.rt.update(|s, _| {
            s.apply_overview(mahcode_app::model::overview::worker::Message::Fetched(
                mahcode_app::model::overview::api::Want::Sessions,
                Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
                    mahcode_app::model::overview::types::Session {
                        id: "m-1".to_owned(),
                        parent_session_id: Some("s1".to_owned()),
                        title: Some("Worker".to_owned()),
                        ..Default::default()
                    },
                ])),
            ));
            s.open_managed("m-1");
        });
        h.settle();
        h.click("telemetry-chip");
        assert!(h.rt.find(key).is_some());

        // Tap the owning bot in the sidebar while its managed session was open.
        h.rt.update(|s, _| s.select("b1"));
        h.settle();
        assert!(
            h.rt.find(key).is_none(),
            "{name}: switching from managed session back to its bot closes {key}"
        );
        assert!(h.rt.find("overview-sheet").is_none());
    }
}

#[test]
fn opening_settings_or_status_overlays_closes_sheets_and_popover() {
    let mut h = chat("tel_set_phone", PHONE);
    h.tap("telemetry-chip");
    assert!(h.rt.find("telemetry-sheet").is_some());
    h.rt.update(|s, _| s.open_app_settings(None));
    h.settle();
    assert!(
        h.rt.find("telemetry-sheet").is_none(),
        "settings closes telemetry sheet"
    );

    h.rt.update(|s, _| s.close_app_settings());
    h.settle();
    h.click("overview-toggle");
    assert!(h.rt.find("overview-sheet").is_some());
    h.rt.update(|s, _| s.open_app_settings(None));
    h.settle();
    assert!(
        h.rt.find("overview-sheet").is_none(),
        "settings closes overview sheet"
    );

    let mut d = chat("tel_set_desk", DESKTOP);
    d.click("telemetry-chip");
    assert!(d.rt.find("telemetry-popover").is_some());
    d.rt.update(|s, _| s.open_app_settings(None));
    d.settle();
    assert!(
        d.rt.find("telemetry-popover").is_none(),
        "settings closes telemetry popover"
    );
}

#[test]
fn panel_edge_states_and_session_rows() {
    let mut h = chat("tel_edges", PHONE);
    h.rt.update(|s, _| {
        s.models = vec![mahcode_app::model::types::Model {
            id: "claude-code/claude-sonnet-4".to_owned(),
            name: "Claude Sonnet 4".to_owned(),
            provider: "claude-code".to_owned(),
            context_window: Some(200_000),
            is_default: true,
            ..Default::default()
        }];
        s.bots[0].selected_model = None;
    });
    let sent = wire_tap(&mut h);

    // Watchdog unavailable + compaction settings invalid.
    event(
        &mut h,
        r#"{"kind":"event","type":"watchdog_status","session_id":"s1",
        "enabled":false,"available":false,"frequency_seconds":null,"running":false}"#,
    );
    event(
        &mut h,
        r#"{"kind":"event","type":"project_compaction_settings","session_id":"s1",
        "model":null,"context_limit":null,"session_model_context_window":200000,
        "custom_prompt":false,"settings_valid":false}"#,
    );

    h.tap("telemetry-chip");
    assert!(
        h.rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("unavailable (.mc/watchdog.md)"))
    );
    assert!(
        h.rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Unavailable (.mc/compact.md)"))
    );

    // Compact now is disabled while running or disconnected.
    h.rt.update(|s, _| s.bots[0].status = "running".to_owned());
    h.settle();
    sent.borrow_mut().clear();
    h.click("telemetry-compact");
    assert!(sent.borrow().is_empty(), "disabled while running");

    h.rt.update(|s, _| {
        s.bots[0].status = "idle".to_owned();
        s.online = false;
    });
    h.settle();
    h.click("telemetry-compact");
    assert!(sent.borrow().is_empty(), "disabled while disconnected");
}

#[test]
fn cmd_i_toggles_telemetry_on_desktop_and_phone() {
    for (name, size, key) in [
        ("tel_cmdi_phone", PHONE, "telemetry-sheet"),
        ("tel_cmdi_desk", DESKTOP, "telemetry-popover"),
    ] {
        let mut h = chat(name, size);
        h.click("composer-box");
        let shortcut = rune::KeyEvent {
            key: Key::Text("i".into()),
            mods: rune::Mods::CTRL,
        };
        h.rt.key(shortcut.clone());
        h.settle();
        assert!(h.rt.find(key).is_some(), "{name}: Cmd/Ctrl+I opens {key}");
        h.rt.update(|s, _| s.toggle_telemetry());
        h.settle();
        assert!(h.rt.find(key).is_none(), "{name}: Cmd/Ctrl+I closes {key}");
    }
}

#[test]
fn prepending_older_messages_leaves_token_totals_unchanged() {
    let mut h = chat("tel_prepend", PHONE);
    h.tap("telemetry-chip");
    assert_eq!(h.text("telemetry-input"), "42,000");
    assert_eq!(h.text("telemetry-total"), "43,200");

    h.rt.update(|s, _| {
        let chat = s.chats.get_mut("s1").unwrap();
        chat.transcript
            .prepend_older(mahcode_app::model::types::Page {
                messages: vec![answer("old-1", usage(99_000, 5_000, 200_000))],
                has_more: false,
            });
    });
    h.settle();
    assert_eq!(h.text("telemetry-input"), "42,000");
    assert_eq!(h.text("telemetry-total"), "43,200");
}

#[test]
fn refresh_telemetry_quota_falls_back_to_default_model_and_loading_has_no_layers() {
    let mut h = chat("tel_quota_fb", PHONE);
    let (tx, rx) = std::sync::mpsc::channel();
    h.rt.update(|s, _| {
        s.overview.connect(tx);
        s.bots[0].selected_model = None;
        s.models = vec![mahcode_app::model::types::Model {
            id: "claude-code/claude-sonnet-4".to_owned(),
            name: "Claude Sonnet 4".to_owned(),
            provider: "claude-code".to_owned(),
            context_window: Some(200_000),
            is_default: true,
            ..Default::default()
        }];
    });
    h.tap("telemetry-chip");
    let cmds: Vec<_> = rx.try_iter().collect();
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            mahcode_app::model::overview::worker::Command::Fetch(
                mahcode_app::model::overview::api::Want::Quota { .. }
            )
        )),
        "opening telemetry with no selected_model requests quota via default model"
    );
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "telemetry sheet has no layers while quota is loading"
    );
}

#[test]
fn telemetry_panel_text_details() {
    let mut h = chat("tel_text_details", PHONE);
    h.tap("telemetry-chip");
    let theme = mahcode_app::ui::kit::Theme::new(true);
    let all = h.rt.elements();

    let used_el = all
        .iter()
        .find(|e| e.text.as_deref() == Some("42,000"))
        .expect("used figure");
    let window_el = all
        .iter()
        .find(|e| e.text.as_deref() == Some(" / 200,000"))
        .expect("window figure");
    assert_eq!(used_el.text_color, Some(theme.fg));
    assert_eq!(window_el.text_color, Some(theme.muted));

    let session_model = all
        .iter()
        .find(|e| e.text.as_deref() == Some("session model"))
        .expect("session model placeholder");
    assert_eq!(session_model.text_color, Some(theme.muted));

    let regular_family = session_model
        .text_style
        .as_ref()
        .and_then(|s| s.family.clone());
    let session_id = all
        .iter()
        .filter(|e| e.key.as_deref() == Some("telemetry-model"))
        .nth(1)
        .expect("session model id");
    let session_style = session_id.text_style.as_ref().expect("session model style");
    assert_eq!(session_style.size, 12.0, "session model id must be 12px");
    assert!(
        session_style.family.is_some() && session_style.family != regular_family,
        "session model id must be mono, got {:?}",
        session_style.family
    );

    event(
        &mut h,
        r#"{"kind":"event","type":"project_compaction_settings","session_id":"s1",
        "model":"anthropic/claude-haiku-4","context_limit":null,"session_model_context_window":200000,
        "custom_prompt":false,"settings_valid":true}"#,
    );
    let compaction_id =
        h.rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("anthropic/claude-haiku-4"))
            .expect("compaction model id");
    let compaction_style = compaction_id
        .text_style
        .as_ref()
        .expect("compaction model style");
    assert_eq!(
        compaction_style.size, 12.0,
        "compaction model id must be 12px"
    );
    assert_eq!(
        compaction_style.family, session_style.family,
        "compaction model id must be mono when set"
    );
}

#[test]
fn tab_click_close_workspace_and_server_switch_close_and_follow_telemetry() {
    // 1. Tab click & closing the focused tab on desktop: telemetry chip follows focused tab,
    //    and an open telemetry popover closes.
    let mut h = chat("tel_tabs", DESKTOP);
    let first_tab = h
        .state(|s| {
            s.layout
                .as_ref()
                .and_then(|l| l.groups[&l.active_group_id].active_tab_id.clone())
        })
        .expect("first tab");
    h.click(&format!("pin-tab-{first_tab}"));
    h.click("bot-b2");
    h.serve();
    assert_eq!(h.state(|s| s.chat_id()), Some("s2".to_owned()));
    assert_eq!(h.text("telemetry-percent"), "—");

    // Change s2 usage so tab switch visibly changes the ring, then open popover and click tab 1.
    step(&mut h, "s2", 100_000);
    assert_eq!(h.text("telemetry-percent"), "50%");
    h.click("telemetry-chip");
    assert!(h.rt.find("telemetry-popover").is_some());

    let group_id = h.state(|s| s.layout.as_ref().unwrap().active_group_id.clone());
    h.rt.update(|s, _| s.activate_layout_tab(&group_id, &first_tab));
    h.settle();
    assert!(
        h.rt.find("telemetry-popover").is_none(),
        "tab click closes telemetry popover"
    );
    assert_eq!(h.state(|s| s.chat_id()), Some("s1".to_owned()));
    assert_eq!(h.text("telemetry-percent"), "21%");

    // Open popover on s1, then close the focused tab -> popover closes and focus moves to s2.
    h.click("telemetry-chip");
    assert!(h.rt.find("telemetry-popover").is_some());
    h.rt.update(|s, _| s.close_focused_tab());
    h.settle();
    assert!(
        h.rt.find("telemetry-popover").is_none(),
        "closing focused tab closes telemetry popover"
    );
    assert_eq!(h.state(|s| s.chat_id()), Some("s2".to_owned()));
    assert_eq!(h.text("telemetry-percent"), "50%");

    // 2. Workspace switch closes telemetry popover and overview sheet.
    h.click("telemetry-chip");
    assert!(h.rt.find("telemetry-popover").is_some());
    h.rt.update(|s, _| {
        s.overview.sheet.open();
        s.layout_sync.ensure_workspace(Some("ws-1"));
        s.overview.store.apply(
            &mahcode_app::model::overview::api::Want::Sessions,
            Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
                mahcode_app::model::overview::types::Session {
                    id: "ws2-s1".to_owned(),
                    workspace_id: Some("ws-2".to_owned()),
                    project_id: "p1".to_owned(),
                    title: Some("Other WS".to_owned()),
                    status: "idle".to_owned(),
                    ..Default::default()
                },
            ])),
        );
        s.open_managed("ws2-s1");
    });
    h.settle();
    assert!(
        h.rt.find("telemetry-popover").is_none(),
        "workspace switch closes telemetry popover"
    );
    assert!(
        !h.state(|s| s.overview.sheet.is_mounted()),
        "workspace switch closes overview sheet"
    );

    // 3. Server switch closes telemetry popover and overview sheet.
    let mut h = chat("tel_srv_switch", DESKTOP);
    h.click("telemetry-chip");
    assert!(h.rt.find("telemetry-popover").is_some());
    h.rt.update(|s, _| {
        s.overview.sheet.open();
        s.servers.servers.push(mahcode_app::model::servers::Server {
            id: "srv-2".to_owned(),
            name: "Second".to_owned(),
            base_url: "http://127.0.0.1:4999".to_owned(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        });
        s.switch_server("srv-2");
    });
    h.settle();
    assert!(
        h.rt.find("telemetry-popover").is_none(),
        "server switch closes telemetry popover"
    );
    assert!(
        !h.state(|s| s.overview.sheet.is_mounted()),
        "server switch closes overview sheet"
    );
}
