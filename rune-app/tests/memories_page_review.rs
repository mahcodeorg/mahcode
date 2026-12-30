//! Memories page: races, events, page flags and server switches (A3 review).

mod memories_support;

use std::sync::mpsc;

use mahcode_app::model::api::Client;
use mahcode_app::model::overview::types::Automation;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::settings::memory::MemoryStatus;
use mahcode_app::model::settings::types::{StampedCommand, StampedReply};
use mahcode_app::model::settings::worker;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::automations::open_automations_page;
use mahcode_app::ui::memories::{MemoriesDropdown, MemorySubTab};
use mahcode_app::ui::{ActivePage, State, SwitchOutcome};
use memories_support::*;
use rune::{Ime, Key, KeyEvent, Mods};

fn event(state: &mut State, ev: Event) {
    state.live(Incoming::Messages(vec![ServerMessage::Event(ev)]));
}

fn posts(h: &Harness) -> usize {
    h._server
        .state
        .lock()
        .unwrap()
        .requests
        .iter()
        .filter(|(m, p)| m == "POST" && p == "/api/memory/reflect")
        .count()
}

/// Runs queued settings commands on `source` and keeps the replies, unapplied.
fn run_queued(h: &Harness) -> Vec<StampedReply> {
    h.pref_rx
        .try_iter()
        .map(|c: StampedCommand| StampedReply {
            generation: c.generation,
            reply: worker::execute(&h.source, c.command),
        })
        .collect()
}

#[test]
fn search_waits_for_a_pause_and_older_replies_are_dropped() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| state.set_memories_sub_tab(MemorySubTab::Memories));
    h.serve();
    let _ = h.pref_rx.try_iter().count();

    h.rt.update(|state, _| {
        state.memories.search_edit.text = "clippy".into();
        state.on_memories_search_change();
    });
    // Typing alone sends nothing: the request waits for a pause of 200 ms.
    for _ in 0..4 {
        h.rt.frame(1.0 / 60.0);
    }
    assert!(
        h.pref_rx.try_iter().next().is_none(),
        "sent before the pause"
    );
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
    }
    let first = run_queued(&h);
    assert_eq!(first.len(), 1, "one request after the pause");

    h.rt.update(|state, _| {
        state.memories.search_edit.text = "tests".into();
        state.on_memories_search_change();
    });
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
    }
    let second = run_queued(&h);
    assert_eq!(second.len(), 1);

    // The newer answer lands first, the older one afterwards.
    h.rt.update(|state, _| {
        for reply in second.into_iter().chain(first) {
            state.apply_preferences(reply);
        }
    });
    let ids: Vec<_> =
        h.rt.state
            .memories
            .memories
            .iter()
            .map(|m| m.id.as_str())
            .collect();
    assert_eq!(
        ids,
        ["m2"],
        "the older reply must not replace the newer list"
    );
    assert!(!h.rt.state.memories.memories_loading);
}

#[test]
fn run_now_stays_busy_until_the_finished_event() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    assert!(h.has("memories-reflection-run-btn"));
    h.rt.click("memories-reflection-run-btn");
    h.serve();
    assert_eq!(posts(&h), 1);
    assert!(h.rt.state.memories.running);
    // The run row is "running" on the server; a click now does nothing.
    h.rt.click("memories-reflection-run-btn");
    h.serve();
    assert_eq!(posts(&h), 1, "no second POST while it runs");

    // The daemon ends the run: runs and memories are read again, the button works again.
    {
        let mut st = h._server.state.lock().unwrap();
        st.runs[0].status = mahcode_app::model::settings::memory::ReflectionRunStatus::Succeeded;
    }
    h.rt.update(|state, _| event(state, Event::ReflectionFinished {}));
    h.serve();
    assert!(!h.rt.state.memories.running);
    assert!(!h.rt.state.memories.triggering);
    h.rt.click("memories-reflection-run-btn");
    h.serve();
    assert_eq!(posts(&h), 2, "Run now is live again after the event");
}

#[test]
fn double_run_now_sends_one_request() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.trigger_memory_reflection();
        state.trigger_memory_reflection();
    });
    h.serve();
    assert_eq!(posts(&h), 1);
}

#[test]
fn started_event_marks_a_run_in_progress() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    assert!(!h.rt.state.memories.running);
    h._server.state.lock().unwrap().runs[0].status =
        mahcode_app::model::settings::memory::ReflectionRunStatus::Running;
    h.rt.update(|state, _| event(state, Event::ReflectionStarted {}));
    h.serve();
    assert!(h.rt.state.memories.running);
    h._server.state.lock().unwrap().runs[0].status =
        mahcode_app::model::settings::memory::ReflectionRunStatus::Succeeded;
    h.rt.update(|state, _| event(state, Event::ReflectionFinished {}));
    h.serve();
    assert!(!h.rt.state.memories.running);
}

#[test]
fn reconnect_keeps_an_unsaved_reflection_draft() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.set_reflection_enabled(false);
        state.memories.min_idle_edit.text = "120".into();
        state.sync_reflection_text_fields();
    });
    h._server.state.lock().unwrap().settings.run_at = "05:00".into();
    h.rt.update(|state, _| {
        state.live(Incoming::Down);
        state.live(Incoming::Up);
    });
    h.serve();
    let mem = &h.rt.state.memories;
    assert!(!mem.draft.enabled, "the unsaved switch survives");
    assert_eq!(mem.min_idle_edit.text, "120");
    assert_eq!(mem.draft.min_idle_minutes, 120);
    assert_eq!(mem.saved.run_at, "05:00", "the server's copy is still read");
    assert_eq!(mem.run_at_edit.text, "03:00", "the field is left alone");
    assert!(h.rt.state.reflection_dirty());
}

#[test]
fn reconnect_replaces_a_clean_reflection_draft() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h._server.state.lock().unwrap().settings.run_at = "05:00".into();
    h.rt.update(|state, _| {
        state.live(Incoming::Down);
        state.live(Incoming::Up);
    });
    h.serve();
    assert_eq!(h.rt.state.memories.draft.run_at, "05:00");
    assert_eq!(h.rt.state.memories.run_at_edit.text, "05:00");
}

#[test]
fn bad_numbers_show_an_error_and_block_save() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    for (field, bad) in [("min", "abc"), ("min", "4"), ("max", "0"), ("max", "501")] {
        h.rt.update(|state, _| {
            state.memories.min_idle_edit.text = "60".into();
            state.memories.max_sessions_edit.text = "50".into();
            if field == "min" {
                state.memories.min_idle_edit.text = bad.into();
            } else {
                state.memories.max_sessions_edit.text = bad.into();
            }
            state.sync_reflection_text_fields();
            state.set_reflection_enabled(false);
            state.save_memory_settings();
        });
        h.serve();
        assert!(
            h.rt.state.min_idle_invalid() || h.rt.state.max_sessions_invalid(),
            "{field}={bad}"
        );
        assert!(
            !h.rt.state.memories.saving,
            "{field}={bad} must not be sent"
        );
        assert!(h.rt.state.memories.saved.enabled, "{field}={bad}");
    }
    // Back to valid numbers: Save goes through.
    h.rt.update(|state, _| {
        state.memories.min_idle_edit.text = "5".into();
        state.memories.max_sessions_edit.text = "500".into();
        state.sync_reflection_text_fields();
        state.save_memory_settings();
    });
    h.serve();
    let saved = h._server.state.lock().unwrap().settings.clone();
    assert_eq!(
        (saved.min_idle_minutes, saved.max_sessions_per_run),
        (5, 500)
    );
}

#[test]
fn run_now_says_why_it_is_dead() {
    let mut state = sample_server_state();
    state.settings.model = None;
    let h = Harness::new(state, WIDE, true);
    assert!(h.has("memories-run-reason"));
    let reason =
        h.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("memories-run-reason"))
            .and_then(|e| e.text);
    assert_eq!(reason.as_deref(), Some("Select a reflection model first"));
}

#[test]
fn late_pin_and_reject_replies_do_not_touch_the_open_editor() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| state.set_memories_sub_tab(MemorySubTab::Memories));
    h.serve();
    // m2 vanished on the server, so rejecting it fails; an editor on m1 is open meanwhile.
    h._server
        .state
        .lock()
        .unwrap()
        .memories
        .retain(|m| m.id != "m2");
    h.rt.update(|state, _| {
        state.toggle_pin_memory("m1".into(), MemoryStatus::Pinned);
        state.reject_memory("m2".into());
        state.start_edit_memory("m1".into(), "Edited".into());
        state.close_memories_page();
    });
    h.serve();
    let mem = &h.rt.state.memories;
    assert!(mem.busy_ids.is_empty(), "{:?}", mem.busy_ids);
    assert_eq!(mem.editing_id.as_deref(), Some("m1"), "the editor stays");
    assert!(
        mem.memories_error.is_none(),
        "an unrelated failure is not the editor's"
    );
    let m1 = mem.memories.iter().find(|m| m.id == "m1").unwrap();
    assert_eq!(m1.status, MemoryStatus::Active, "the unpin was applied");
}

#[test]
fn automations_over_memories_and_back() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
        state.toggle_memories_dropdown(MemoriesDropdown::FilterScope);
    });
    h.settle();
    let menu = format!("{}-list", MemoriesDropdown::FilterScope.anchor_key());
    assert!(h.has(&menu), "the dropdown is open on Memories");

    h.rt.update(|state, _| open_automations_page(state));
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Automations);
    assert!(h.has("auto-header"));
    assert!(!h.has("memories-view"));
    assert!(
        !h.has(&menu),
        "a Memories overlay must not draw over Automations"
    );
    assert!(h.rt.state.memories.open_dropdown.is_none());

    // Closing the page shows the chat, not the page underneath.
    h.rt.update(|state, _| state.close_automations_page());
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
    assert!(!h.has("memories-view"));
    assert!(!h.has("auto-header"));

    // The other way round: Memories over Automations.
    h.rt.update(|state, _| {
        open_automations_page(state);
        state.automations.deleting = Some(Automation {
            id: "a1".into(),
            name: "Nightly".into(),
            ..Default::default()
        });
        state.open_memories_page();
    });
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Memories);
    assert!(h.has("memories-view"));
    assert!(!h.has("auto-header"));
    h.rt.update(|state, _| state.close_memories_page());
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
    assert!(!h.has("auto-header"));
}

#[test]
fn select_with_an_unknown_bot_keeps_the_page() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| state.select("no-such-bot"));
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Memories);
    assert!(h.has("memories-view"));
}

#[test]
fn a_server_switch_starts_a_new_generation_and_empties_the_page() {
    let server_a = FakeServer::start(sample_server_state());
    let server_b = FakeServer::start(ServerState::default());
    let source_a = Source::Daemon(Client::new(&server_a.url));
    let (send, _requests) = mpsc::channel();
    let (pref_tx, pref_rx) = mpsc::channel();
    let mut state = State::new(server_a.url.clone(), send);
    state.preferences.connect(pref_tx);
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: ["a", "b"]
            .iter()
            .zip([&server_a.url, &server_b.url])
            .map(|(id, url)| Server {
                id: (*id).into(),
                name: id.to_uppercase(),
                base_url: url.clone(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            })
            .collect(),
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
    state.open_memories_page();
    // Server A answers, but the answers are held back.
    let held: Vec<StampedReply> = pref_rx
        .try_iter()
        .map(|c: StampedCommand| StampedReply {
            generation: c.generation,
            reply: worker::execute(&source_a, c.command),
        })
        .collect();
    assert!(!held.is_empty());
    assert!(held.iter().any(|r| matches!(
        r.reply,
        mahcode_app::model::settings::types::Reply::MemoriesLoaded { .. }
    )));

    let before = state.generation;
    assert_eq!(state.switch_server("b"), SwitchOutcome::Switched);
    // `connection.rs` drops every reply tagged with an older generation; the page is empty
    // again, so a reply from A could only ever be shown if that check were missing.
    assert_ne!(
        state.generation, before,
        "the switch must start a new generation"
    );
    assert!(state.memories.memories.is_empty());
    assert!(state.memories.runs.is_empty());
    assert!(!state.memories.reflection_loaded);
    drop(held);
}

#[test]
fn typing_in_the_row_editor_inside_the_virtual_list() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| state.set_memories_sub_tab(MemorySubTab::Memories));
    h.serve();
    h.rt.click("memories-edit-m1");
    h.serve();
    assert_eq!(h.rt.state.memories.editing_id.as_deref(), Some("m1"));
    h.rt.click("memories-edit-textarea");
    h.settle();
    // Real key events: select all, delete, type a new text.
    h.rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    h.rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    h.settle();
    assert!(h.rt.state.memories.edit_content.text.is_empty());
    h.rt.ime(Ime::Commit("Prefer small commits".into()));
    h.settle();
    assert_eq!(
        h.rt.state.memories.edit_content.text,
        "Prefer small commits"
    );
    // The row repainted with the new text and Save works.
    h.rt.click("memories-save-edit-m1");
    h.serve();
    let content = h
        ._server
        .state
        .lock()
        .unwrap()
        .memories
        .iter()
        .find(|m| m.id == "m1")
        .unwrap()
        .content
        .clone();
    assert_eq!(content, "Prefer small commits");
    assert!(h.rt.state.memories.editing_id.is_none());
}

#[test]
fn opening_an_unlisted_session_closes_either_page() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| state.open_unlisted("s-unlisted"));
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
    assert_eq!(h.rt.state.managed_session_id(), Some("s-unlisted"));
    assert!(!h.has("memories-view"));

    h.rt.update(|state, _| {
        open_automations_page(state);
        state.open_unlisted("s-other");
    });
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
    assert!(!h.has("auto-header"));
}
