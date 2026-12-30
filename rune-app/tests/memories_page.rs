//! Integration tests for the Memories page with a local fixture HTTP server.

mod memories_support;

use memories_support::*;

use std::sync::mpsc;

use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::{Automation, Session};
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::settings::memory::{
    MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryStatus,
};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::automations::{
    AutomationRoute, actions as auto_actions, open_automations_page,
};
use mahcode_app::ui::memories::MemorySubTab;
use mahcode_app::ui::{ActivePage, Request, State, SwitchOutcome};

#[test]
fn reflection_settings_save_fail_and_runs_list() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    assert_eq!(h.rt.state.active_page, ActivePage::Memories);
    assert!(h.has("memories-reflection-section"));
    assert!(h.has("memories-runs-section"));
    assert!(h.has("memories-run-r1"));
    assert!(h.has("memories-run-r2"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    // Toggle nightly self-reflection -> dirty -> Save changes
    h.rt.click("memories-reflection-enabled");
    h.settle();
    h.rt.click("memories-reflection-save-btn");
    h.serve();
    assert!(!h.rt.state.memories.draft.enabled);
    assert!(!h.rt.state.memories.saved.enabled);
    assert!(h.rt.state.memories.reflection_error.is_none());

    // Failed save surfaces error
    {
        let mut st = h._server.state.lock().unwrap();
        st.fail_settings_put = Some("invalid run_at".into());
    }
    h.rt.click("memories-reflection-enabled");
    h.settle();
    h.rt.click("memories-reflection-save-btn");
    h.serve();
    assert_eq!(
        h.rt.state.memories.reflection_error.as_deref(),
        Some("invalid run_at")
    );
    assert!(h.has("memories-reflection-error"));
}

#[test]
fn memories_list_search_empty_create_edit_pin_reject_delete() {
    let mut h = Harness::new(sample_server_state(), WIDE, false);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
    });
    h.settle();
    assert!(h.has("memories-group-global"));
    assert!(h.has("memories-group-project:p1"));
    assert!(h.has("memories-row-m1"));
    assert!(h.has("memories-row-m2"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    // Search narrows list and empty shows empty state
    h.rt.update(|state, _| {
        state.memories.search_edit.text = "clippy".into();
        state.on_memories_search_change();
    });
    h.serve();
    assert!(h.has("memories-row-m1"));
    assert!(!h.has("memories-row-m2"));

    h.rt.update(|state, _| {
        state.memories.search_edit.text = "nonexistent-xyz".into();
        state.on_memories_search_change();
    });
    h.serve();
    assert!(h.has("memories-empty"));

    // Clear search
    h.rt.update(|state, _| {
        state.memories.search_edit.text.clear();
        state.on_memories_search_change();
    });
    h.serve();

    // Create memory
    h.rt.click("memories-add-toggle");
    h.settle();
    assert!(h.has("memories-add-form"));
    h.rt.update(|state, _| {
        state.memories.new_content.text = "Prefer early returns".into();
    });
    h.settle();
    h.rt.click("memories-new-save");
    h.serve();
    assert!(!h.rt.state.memories.adding);
    assert!(h.has("memories-row-m-new-1"));

    // Pin toggle on m2
    h.rt.click("memories-pin-m2");
    h.serve();
    assert_eq!(
        h.rt.state
            .memories
            .memories
            .iter()
            .find(|m| m.id == "m2")
            .unwrap()
            .status,
        MemoryStatus::Pinned
    );

    // Edit m2
    h.rt.click("memories-edit-m2");
    h.settle();
    assert!(h.has("memories-edit-textarea"));
    h.rt.update(|state, _| {
        state.memories.edit_content.text = "Updated workflow note".into();
    });
    h.settle();
    h.rt.click("memories-save-edit-m2");
    h.serve();
    assert_eq!(
        h.rt.state
            .memories
            .memories
            .iter()
            .find(|m| m.id == "m2")
            .unwrap()
            .content,
        "Updated workflow note"
    );

    // Reject m-new-1 (removes from Active+Pinned view)
    h.rt.click("memories-reject-m-new-1");
    h.serve();
    assert!(!h.has("memories-row-m-new-1"));

    // Delete asks first, then deletes
    h.rt.click("memories-delete-m2");
    h.settle();
    assert!(h.has("memories-confirm-delete-m2"));
    assert!(h.has("memories-row-m2"));
    h.rt.click("memories-confirm-delete-m2");
    h.serve();
    assert!(!h.has("memories-row-m2"));
}

#[test]
fn memories_error_states_and_phone_layout() {
    let mut initial = sample_server_state();
    initial.fail_settings_get = Some("settings unavailable".into());
    initial.fail_memories_get = Some("memories unavailable".into());
    let mut h = Harness::new(initial, PHONE, true);
    assert!(h.has("memories-reflection-error"));
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
    });
    h.settle();
    assert!(h.has("memories-list-error"));
    assert!(!h.rt.has_layer_effects_in_chunks());
}

#[test]
fn memories_virtual_list_with_1000_items_builds_only_screenful() {
    let initial = ServerState {
        memories: (0..1000)
            .map(|i| MemoryRecord {
                id: format!("m-{i:04}"),
                scope: MemoryScope::Global,
                kind: MemoryKind::UserPreference,
                content: format!("Memory preference #{i:04}"),
                confidence: 0.9,
                confirm_count: 1,
                status: MemoryStatus::Active,
                source: MemorySource::Reflection,
                last_confirmed_at: format!("2026-12-{:02}T00:00:00Z", 1 + (i % 28)),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };

    let mut h = Harness::new(initial, WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
        // Expand Global group so all 1000 rows are in the virtual list.
        state.toggle_memory_group_expanded("global".into());
    });
    h.settle();

    assert!(h.has("memories-virtual-list"));
    let built_rows = (0..1000)
        .filter(|i| h.has(&format!("memories-row-m-{i:04}")))
        .count();
    assert!(
        built_rows > 0 && built_rows <= 30,
        "expected only a screenful of virtual rows to be built, got {built_rows}"
    );
    assert!(!h.has("memories-row-m-0950"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    let ver_before = h.rt.state.memories.list_cache.borrow().version;
    h.settle();
    let ver_after = h.rt.state.memories.list_cache.borrow().version;
    assert_eq!(
        ver_before, ver_after,
        "redraws without data changes must reuse cached virtual rows"
    );
}

#[test]
fn picking_a_chat_or_managed_session_closes_memories_page() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    let bot_id = h.rt.state.bots[0].id.clone();
    // Test both initial open and re-selecting the already-selected bot.
    for _ in 0..2 {
        h.rt.update(|state, _| {
            state.open_memories_page();
            assert_eq!(state.active_page, ActivePage::Memories);
            state.select(&bot_id);
        });
        h.serve();
        assert_eq!(h.rt.state.active_page, ActivePage::Chat);
        assert!(h.rt.presented("memories-view").is_none());
    }

    // Managed session also closes Memories page.
    h.rt.update(|state, _| {
        state.overview.store.apply(
            &Want::Sessions,
            Ok(Data::Sessions(vec![Session {
                id: "managed-1".into(),
                title: Some("Managed".into()),
                ..Default::default()
            }])),
        );
        state.open_memories_page();
        state.open_managed("managed-1");
    });
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
    assert_eq!(h.rt.state.managed_session_id(), Some("managed-1"));
}

#[test]
fn server_switch_resets_memories_and_automations_state() {
    let server_a = FakeServer::start(sample_server_state());
    let server_b = FakeServer::start(ServerState::default());
    let (send, _requests) = mpsc::channel();
    let mut state = State::new(server_a.url.clone(), send);
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![
            Server {
                id: "a".into(),
                name: "A".into(),
                base_url: server_a.url.clone(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            },
            Server {
                id: "b".into(),
                name: "B".into(),
                base_url: server_b.url.clone(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            },
        ],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());

    // Populate both Memories and Automations page state including open editors and pending flags.
    state.open_memories_page();
    state.memories.memories = sample_server_state().memories;
    state.memories.adding = true;
    state.memories.new_content.text = "unsaved note".into();
    state.memories.editing_id = Some("m1".into());
    state.memories.saving_edit_id = Some("m1".into());
    state.memories.confirm_delete_id = Some("m2".into());
    state.memories.deleting_id = Some("m2".into());
    state.memories.busy_ids.insert("m1".into());

    state.active_page = ActivePage::Automations;
    state.automations.items = vec![Automation {
        id: "auto-1".into(),
        name: "Nightly".into(),
        ..Default::default()
    }];
    auto_actions::navigate(&mut state, AutomationRoute::New { from: None });
    state.automations.deleting = Some(Automation {
        id: "auto-1".into(),
        ..Default::default()
    });

    assert_eq!(state.switch_server("b"), SwitchOutcome::Switched);

    assert_eq!(state.active_page, ActivePage::Chat);
    assert!(state.memories.memories.is_empty());
    assert!(!state.memories.adding);
    assert!(state.memories.new_content.text.is_empty());
    assert!(state.memories.editing_id.is_none());
    assert!(state.memories.saving_edit_id.is_none());
    assert!(state.memories.confirm_delete_id.is_none());
    assert!(state.memories.deleting_id.is_none());
    assert!(state.memories.busy_ids.is_empty());

    assert!(state.automations.items.is_empty());
    assert!(state.automations.editor.is_none());
    assert!(state.automations.deleting.is_none());
    assert_eq!(state.automations.route, AutomationRoute::List);
}

#[test]
fn reconnect_refreshes_open_memories_page() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
    });
    h.settle();
    assert_eq!(h.rt.state.memories.memories.len(), 2);

    h._server.state.lock().unwrap().memories.clear();
    h.rt.update(|state, _| {
        state.live(Incoming::Down);
        state.live(Incoming::Up);
    });
    h.serve();
    assert!(h.rt.state.memories.memories.is_empty());
}

#[test]
fn mark_read_is_skipped_under_memories_and_automations_pages() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    let bot_id = h.rt.state.bots[0].id.clone();
    let session_id = h.rt.state.bots[0].session_id.clone();

    // Select bot, then open Memories page while bot becomes unread.
    h.rt.update(|state, _| {
        state.select(&bot_id);
        state.marks_read = true;
        state.focused = true;
        state.bots[0].unread = true;
        state.open_memories_page();
        // Incoming message while hidden behind Memories page must not mark read.
        state.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::MessageAdded {
                session_id: session_id.clone(),
                message_id: "msg-1".into(),
                role: "assistant".into(),
                content: "hi".into(),
            },
        )]));
        state.set_focused(true);
    });
    h.settle();
    assert!(h.rt.state.bots[0].unread);
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );

    // Same under Automations page.
    h.rt.update(|state, _| {
        state.close_memories_page();
    });
    let _ = h.requests.try_iter().count();
    h.rt.update(|state, _| {
        state.bots[0].unread = true;
        open_automations_page(state);
        state.set_focused(true);
    });
    h.settle();
    assert!(h.rt.state.bots[0].unread);
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );

    // Closing the page marks the revealed chat read.
    h.rt.update(|state, _| {
        state.close_automations_page();
    });
    h.settle();
    assert!(!h.rt.state.bots[0].unread);
    assert!(
        h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );
}

#[test]
fn late_save_or_delete_reply_does_not_close_other_editor() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
        // Start deleting m1, then switch to editing m2 before the delete reply lands.
        state.ask_delete_memory("m1".into());
        state.confirm_delete_memory("m1".into());
        state.start_edit_memory("m2".into(), "Keep unit tests".into());
    });
    h.serve();
    assert!(
        !h.rt.state.memories.memories.iter().any(|m| m.id == "m1"),
        "m1 should be deleted"
    );
    assert_eq!(
        h.rt.state.memories.editing_id.as_deref(),
        Some("m2"),
        "m2 editor must remain open after m1 delete finishes"
    );

    // Start saving m2, cancel and open add-memory form before save reply lands.
    h.rt.update(|state, _| {
        state.memories.edit_content.text = "Edited m2".into();
        state.save_edit_memory("m2".into());
        state.cancel_edit_memory();
        state.toggle_add_memory();
        state.memories.new_content.text = "In-progress new memory".into();
    });
    h.serve();
    assert!(h.rt.state.memories.adding);
    assert_eq!(
        h.rt.state.memories.new_content.text,
        "In-progress new memory"
    );
}
