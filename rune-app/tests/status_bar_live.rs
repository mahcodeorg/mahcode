//! The status bar's reads and live events: request order, late replies, reconnects, closing
//! overlays, and what a live change repaints. No timers, no sockets: every reply is handed in.

mod status_bar_common;

use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message;
use mahcode_app::model::servers::Server;
use mahcode_app::model::settings::types::{
    Command, Refusal, Reply, StampedReply, UsageHistory, UsageHistoryPoint, UsageOverview,
};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::{BackgroundProcessWire, Event, ServerMessage};
use mahcode_app::ui::{State, SwitchOutcome};
use status_bar_common::*;

fn cmds(h: &Harness) -> Vec<Command> {
    h.pref_rx.try_iter().map(|c| c.command).collect()
}

fn reply(h: &mut Harness, reply: Reply) {
    h.rt.update(|s, _| {
        s.apply_preferences(StampedReply {
            generation: 0,
            reply,
        })
    });
    h.settle();
}

fn event(h: &mut Harness, event: Event) -> bool {
    let mut changed = false;
    h.rt.update(|s, _| {
        changed = s.live_changed(Incoming::Messages(vec![ServerMessage::Event(event)]));
    });
    h.settle();
    changed
}

fn running_session(id: &str) -> Session {
    Session {
        id: id.into(),
        status: "running".into(),
        ..Default::default()
    }
}

/// Puts a running session into the list and counts its processes.
fn seed_with_one_process(h: &mut Harness, id: &str, process: &str) {
    h.rt.update(|s, _| {
        s.apply_overview(Message::Fetched(
            Want::Sessions,
            Ok(Data::Sessions(vec![running_session(id)])),
        ));
        s.seed_running_processes();
    });
    assert!(
        cmds(h)
            .iter()
            .any(|c| matches!(c, Command::LoadSessionProcesses { session_id } if session_id == id))
    );
    reply(
        h,
        Reply::SessionProcessesLoaded {
            session_id: id.into(),
            result: Ok(vec![process.into()]),
        },
    );
}

fn usage_with(ids: &[&str]) -> UsageOverview {
    let mut all = invented_usage();
    all.providers.retain(|p| ids.contains(&p.id.as_str()));
    all
}

fn seqs(commands: &[Command]) -> Vec<u64> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::LoadUsageOverview { seq }
            | Command::RefreshUsageAll { seq }
            | Command::RefreshUsageProvider { seq, .. } => Some(*seq),
            _ => None,
        })
        .collect()
}

#[test]
fn a_process_that_ends_unseen_is_counted_again_when_its_session_changes() {
    let mut h = Harness::new("sb_proc_gone", WIDE, None);
    seed_with_one_process(&mut h, "s2", "p1");
    assert!(h.rt.presented("status-bar-processes").is_some());
    // Counting did not open a chat entry for a session nobody looked at.
    assert!(!h.rt.state.chats.contains_key("s2"));

    // ProcessFinished never arrives (the daemon only sends it for watched chats); the session
    // goes idle, which is global.
    event(
        &mut h,
        Event::SessionStatusChanged {
            session_id: "s2".into(),
            status: "idle".into(),
        },
    );
    assert!(
        cmds(&h).iter().any(
            |c| matches!(c, Command::LoadSessionProcesses { session_id } if session_id == "s2")
        )
    );
    reply(
        &mut h,
        Reply::SessionProcessesLoaded {
            session_id: "s2".into(),
            result: Ok(Vec::new()),
        },
    );
    assert!(h.rt.presented("status-bar-processes").is_none());
}

#[test]
fn a_process_event_during_a_count_asks_again_and_the_old_answer_is_dropped() {
    let mut h = Harness::new("sb_proc_stale", WIDE, None);
    h.rt.update(|s, _| s.count_session_processes("s2"));
    assert_eq!(cmds(&h).len(), 1);
    // A process began while the question was on its way.
    event(
        &mut h,
        Event::ProcessStarted {
            session_id: "s2".into(),
            process: BackgroundProcessWire {
                id: "p9".into(),
                session_id: "s2".into(),
                status: "running".into(),
                ..Default::default()
            },
        },
    );
    reply(
        &mut h,
        Reply::SessionProcessesLoaded {
            session_id: "s2".into(),
            result: Ok(Vec::new()),
        },
    );
    // The empty answer is not taken for the truth; it is asked again.
    assert_eq!(cmds(&h).len(), 1);
    assert_eq!(h.rt.state.status_bar.running_processes(), 1);
}

#[test]
fn after_a_reconnect_the_count_starts_over() {
    let mut h = Harness::new("sb_proc_reconnect", WIDE, None);
    seed_with_one_process(&mut h, "s2", "p1");
    assert_eq!(h.rt.state.status_bar.running_processes(), 1);

    h.rt.update(|s, _| {
        s.live_changed(Incoming::Down);
        s.live_changed(Incoming::Up);
    });
    h.settle();
    // What was counted may be out of date, so it is dropped and asked for again.
    assert_eq!(h.rt.state.status_bar.running_processes(), 0);
    let commands = cmds(&h);
    assert!(
        commands.iter().any(
            |c| matches!(c, Command::LoadSessionProcesses { session_id } if session_id == "s2")
        )
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::LoadUsageOverview { .. }))
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::LoadRelayStatus))
    );
}

#[test]
fn a_late_history_answer_for_another_range_is_dropped() {
    let mut h = Harness::new("sb_history_range", WIDE, None);
    h.rt.update(|s, _| s.open_usage_history());
    let first = cmds(&h);
    let days = |c: &Command| match c {
        Command::LoadUsageHistory { days, .. } => Some(*days),
        _ => None,
    };
    assert_eq!(first.iter().find_map(days), Some(7));
    h.rt.update(|s, _| s.set_usage_history_range(30));
    assert_eq!(cmds(&h).iter().find_map(days), Some(30));

    let (provider, window) = {
        let sb = &h.rt.state.status_bar;
        (
            sb.history_provider.clone().unwrap(),
            sb.history_window.clone().unwrap(),
        )
    };
    let history = |n: usize| UsageHistory {
        points: (0..n)
            .map(|i| UsageHistoryPoint {
                t: format!("2026-12-{:02}T00:00:00Z", i + 1),
                used_fraction: 0.1,
            })
            .collect(),
    };
    reply(
        &mut h,
        Reply::UsageHistoryLoaded {
            provider: provider.clone(),
            window: window.clone(),
            days: 30,
            result: Ok(history(1)),
        },
    );
    // The 7-day answer comes last, for the same provider and window.
    reply(
        &mut h,
        Reply::UsageHistoryLoaded {
            provider,
            window,
            days: 7,
            result: Ok(history(3)),
        },
    );
    let data = h.rt.state.status_bar.history_data.clone().unwrap();
    assert_eq!(data.points.len(), 1, "7-day data under the 30-day range");
}

#[test]
fn usage_answers_follow_request_order() {
    let mut h = Harness::new("sb_usage_order", WIDE, None);
    let _ = cmds(&h);
    h.rt.update(|s, _| s.load_usage_overview());
    let load = seqs(&cmds(&h))[0];
    h.rt.update(|s, _| s.refresh_all_usage());
    let all = seqs(&cmds(&h))[0];
    assert!(all > load);

    reply(
        &mut h,
        Reply::UsageRefreshedAll {
            seq: all,
            result: Ok(usage_with(&["claude"])),
        },
    );
    assert_eq!(
        h.rt.state
            .app_settings
            .usage_overview
            .as_ref()
            .unwrap()
            .providers
            .len(),
        1
    );
    assert!(h.rt.state.status_bar.usage_refreshing.is_empty());
    // The slower, older read comes last and must not bring the old data back.
    reply(
        &mut h,
        Reply::UsageOverviewLoaded {
            seq: load,
            result: Ok(invented_usage()),
        },
    );
    assert_eq!(
        h.rt.state
            .app_settings
            .usage_overview
            .as_ref()
            .unwrap()
            .providers
            .len(),
        1
    );

    // A refresh of one provider that began before a full read must not roll it back either.
    h.rt.update(|s, _| s.refresh_usage_provider("claude".into()));
    let one = seqs(&cmds(&h))[0];
    h.rt.update(|s, _| s.load_usage_overview());
    let full = seqs(&cmds(&h))[0];
    assert!(full > one);
    reply(
        &mut h,
        Reply::UsageOverviewLoaded {
            seq: full,
            result: Ok(usage_with(&["claude", "codex"])),
        },
    );
    let mut stale = invented_usage().providers.remove(0);
    stale.plan = Some("Old".into());
    reply(
        &mut h,
        Reply::UsageProviderRefreshed {
            provider: "claude".into(),
            seq: one,
            result: Ok(stale),
        },
    );
    let overview = h.rt.state.app_settings.usage_overview.clone().unwrap();
    assert_eq!(overview.providers.len(), 2);
    assert_eq!(overview.providers[0].plan.as_deref(), Some("Max"));
    assert!(h.rt.state.status_bar.usage_refreshing.is_empty());
}

#[test]
fn a_missing_usage_route_means_no_usage_and_one_providers_error_stays_with_it() {
    let mut h = Harness::new("sb_usage_errors", WIDE, None);
    let _ = cmds(&h);
    // One provider fails to refresh: Settings → Quota's error is not touched.
    h.rt.update(|s, _| s.refresh_usage_provider("claude".into()));
    let seq = seqs(&cmds(&h))[0];
    reply(
        &mut h,
        Reply::UsageProviderRefreshed {
            provider: "claude".into(),
            seq,
            result: Err(Refusal {
                status: 500,
                code: None,
                message: "boom".into(),
            }),
        },
    );
    assert!(h.rt.state.app_settings.usage_error.is_none());
    assert_eq!(
        h.rt.state
            .status_bar
            .usage_errors
            .get("claude")
            .map(String::as_str),
        Some("boom")
    );

    // A refresh-all that ends frees only the spinners it started.
    h.rt.update(|s, _| {
        s.status_bar.usage_refreshing.insert("claude".into());
        s.status_bar.usage_refreshing.insert("codex".into());
        s.status_bar.usage_refresh_all_ids.insert("codex".into());
    });
    let full = h.rt.state.status_bar.usage_full_seq;
    reply(
        &mut h,
        Reply::UsageRefreshedAll {
            seq: full,
            result: Ok(invented_usage()),
        },
    );
    assert!(h.rt.state.status_bar.usage_refreshing.contains("claude"));
    assert!(!h.rt.state.status_bar.usage_refreshing.contains("codex"));

    // No usage route at all (404): no providers and no error, as in the web.
    h.rt.update(|s, _| s.load_usage_overview());
    let seq = seqs(&cmds(&h))[0];
    reply(
        &mut h,
        Reply::UsageOverviewLoaded {
            seq,
            result: Err(Refusal {
                status: 404,
                code: None,
                message: "not found".into(),
            }),
        },
    );
    assert!(h.rt.state.app_settings.usage_overview.is_none());
    assert!(h.rt.state.app_settings.usage_error.is_none());
    assert!(h.rt.presented("status-bar-usage-strip").is_none());
}

#[test]
fn a_burst_of_usage_events_is_one_read_and_draws_no_frame() {
    let mut h = Harness::new("sb_usage_burst", WIDE, None);
    let _ = cmds(&h);
    for _ in 0..4 {
        let changed = event(
            &mut h,
            Event::UsageUpdated {
                provider: "claude".into(),
            },
        );
        assert!(!changed, "nothing shows until the read comes back");
    }
    let first = cmds(&h);
    assert_eq!(seqs(&first).len(), 1, "{} commands", first.len());
    // The answer starts the one read the burst asked for after it.
    reply(
        &mut h,
        Reply::UsageOverviewLoaded {
            seq: seqs(&first)[0],
            result: Ok(invented_usage()),
        },
    );
    assert_eq!(seqs(&cmds(&h)).len(), 1);
}

#[test]
fn focus_reads_usage_and_relay_again() {
    let mut h = Harness::new("sb_focus", WIDE, None);
    let _ = cmds(&h);
    h.rt.update(|s, _| s.set_focused(true));
    let commands = cmds(&h);
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::LoadRelayStatus))
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::LoadUsageOverview { .. }))
    );
}

#[test]
fn a_new_chat_closes_what_the_bar_floats() {
    let mut h = Harness::new("sb_close_on_select", WIDE, None);
    let open_all = |h: &mut Harness| {
        h.rt.update(|s, _| {
            s.status_bar.popover_open = true;
            s.status_bar.history_open = true;
            s.status_bar.context_menu_open = true;
            s.status_bar.detail_provider = Some("claude".into());
        });
    };
    let all_closed = |h: &Harness| {
        let sb = &h.rt.state.status_bar;
        !sb.popover_open
            && !sb.history_open
            && !sb.context_menu_open
            && sb.detail_provider.is_none()
    };
    open_all(&mut h);
    h.rt.update(|s, _| s.select("b1"));
    assert!(all_closed(&h), "select");

    open_all(&mut h);
    h.rt.update(|s, _| s.open_unlisted("s9"));
    assert!(all_closed(&h), "open_managed");
}

#[test]
fn a_server_switch_resets_the_status_bar() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut state = State::new("A".into(), tx);
    let entry = |id: &str| Server {
        id: id.into(),
        name: id.into(),
        base_url: format!("http://127.0.0.1:1/{id}"),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    };
    state.servers.servers = vec![entry("a"), entry("b")];
    state.active_server_id = Some("a".into());
    state.status_bar.popover_open = true;
    state.status_bar.history_open = true;
    state.status_bar.usage_seq = 5;
    state
        .status_bar
        .usage_errors
        .insert("claude".into(), "x".into());
    state
        .status_bar
        .proc_running
        .insert("s2".into(), ["p1".to_owned()].into());
    state.status_bar.relay = Some(Default::default());
    assert_eq!(state.switch_server("b"), SwitchOutcome::Switched);
    let sb = &state.status_bar;
    assert!(!sb.popover_open && !sb.history_open);
    assert_eq!(sb.usage_seq, 0);
    assert!(sb.usage_errors.is_empty());
    assert_eq!(sb.running_processes(), 0);
    assert!(sb.relay.is_none());
}

#[test]
fn settings_general_shows_a_notice_until_the_daemons_ui_state_arrived() {
    let mut h = Harness::new("sb_settings_notice", WIDE, None);
    h.rt.update(|s, _| {
        s.sidebar.store.ui_state_loaded = false;
        s.open_app_settings(Some(SettingsSection::General));
    });
    h.settle();
    assert!(h.rt.presented("app-settings-status-bar-notice").is_some());
    assert!(h.rt.presented("app-settings-status-bar-visible").is_none());

    h.rt.update(|s, _| s.sidebar.store.ui_state_loaded = true);
    h.settle();
    assert!(h.rt.presented("app-settings-status-bar-notice").is_none());
    assert!(h.rt.presented("app-settings-status-bar-visible").is_some());
}

#[test]
fn popover_history_and_menu_are_not_drawn_below_900_or_with_the_bar_off() {
    let mut h = Harness::new("sb_overlays_narrow", (800.0, 700.0), None);
    h.rt.update(|s, _| {
        s.status_bar.popover_open = true;
        s.status_bar.history_open = true;
        s.status_bar.context_menu_open = true;
    });
    h.settle();
    assert!(h.rt.presented("status-bar-usage-popover").is_none());
    assert!(h.rt.presented("status-bar-usage-history-dialog").is_none());
    assert!(h.rt.presented("status-bar-menu").is_none());

    let mut w = Harness::new("sb_overlays_off", WIDE, None);
    w.rt.update(|s, _| {
        s.sidebar.store.ui_state.prefs.panels.status_bar_visible = false;
        s.status_bar.popover_open = true;
        s.status_bar.history_open = true;
    });
    w.settle();
    assert!(w.rt.presented("status-bar-usage-popover").is_none());
    assert!(w.rt.presented("status-bar-usage-history-dialog").is_none());
}

#[test]
fn refresh_buttons_show_only_where_the_web_shows_them() {
    let mut h = Harness::new("sb_refresh_buttons", WIDE, None);
    h.click("status-bar-usage-strip");
    // Claude and Codex are fine, so their button waits for the pointer; Antigravity failed.
    assert!(h.rt.presented("usage-popover-refresh-claude").is_none());
    assert!(h.rt.presented("usage-popover-refresh-codex").is_none());
    assert!(
        h.rt.presented("usage-popover-refresh-antigravity")
            .is_some()
    );
    assert!(h.rt.presented("usage-detail-card-claude").is_none());

    let (rect, _) = h.rt.presented("usage-popover-row-claude").unwrap();
    h.rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    h.serve();
    assert!(h.rt.presented("usage-popover-refresh-claude").is_some());
    assert!(h.rt.presented("usage-detail-card-claude").is_some());
    // The card is gone with the popover.
    h.click("status-bar-usage-strip");
    assert!(h.rt.presented("status-bar-usage-popover").is_none());
    assert!(h.rt.state.status_bar.detail_provider.is_none());
}

/// Rune reports damage per draw batch, not per layout box, so this cannot prove that nothing
/// outside the bar was laid out again (there is no layout counter). What it does check: a live
/// change in the bar is not a whole-window repaint, the bar is repainted, and the top of the
/// window (strip, sidebar head) is left alone.
#[test]
fn a_live_change_in_the_bar_is_not_a_whole_window_repaint() {
    let mut h = Harness::new("sb_damage", WIDE, None);
    let (bar, _) = h.rt.presented("status-bar").unwrap();
    h.settle();
    h.rt.frame(1.0 / 60.0);
    h.rt.update(|s, _| {
        s.live_changed(Incoming::Messages(vec![ServerMessage::Event(
            Event::ProcessStarted {
                // No chat is open for it: an open chat would repaint for its own process.
                session_id: "unopened".into(),
                process: BackgroundProcessWire {
                    id: "p1".into(),
                    session_id: "unopened".into(),
                    status: "running".into(),
                    ..Default::default()
                },
            },
        )]));
    });
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.presented("status-bar-processes").is_some());
    let hints = h.rt.damage_hints().expect("damage hints");
    assert!(
        hints.full_reason.is_none(),
        "whole window: {:?}",
        hints.full_reason
    );
    let rects = hints.dirty_rects();
    assert!(!rects.is_empty());
    assert!(rects.iter().any(|r| r[3] as f32 >= bar[1] + bar[3] - 1.0));
    for r in rects {
        assert!(
            r[1] as f32 >= WIDE.1 * 0.25,
            "damage {r:?} reaches the top of the window"
        );
    }
}
