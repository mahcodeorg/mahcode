//! Unit tests for `DiffCache` queue promotion and prefetch skipping.

use std::sync::mpsc;

use serde_json::{Value, json};

use super::cache::{DiffCache, PrefetchItem};
use crate::model::types::{Bot, Message, Role, ToolCall};
use crate::ui::State;

fn edit_args(n: usize) -> Value {
    json!({
        "path": format!("src/f{n}.rs"),
        "old_string": format!("let a = {n};"),
        "new_string": format!("let a = {};", n + 1),
    })
}

fn item(id: &str, n: usize) -> PrefetchItem {
    PrefetchItem {
        call_id: id.to_owned(),
        tool_name: "edit".to_owned(),
        args: edit_args(n),
    }
}

#[test]
fn visible_diff_waiting_in_prefetch_is_promoted_to_urgent() {
    let mut cache = DiffCache::new();
    cache.stop_worker_for_tests();

    cache.prefetch(vec![item("A", 1), item("B", 2), item("C", 3)]);
    let _ = cache.lookup("C", "edit", &edit_args(3));

    let (urgent, prefetch) = cache.queue_ids_for_tests();
    assert_eq!(urgent, vec!["C"]);
    assert_eq!(prefetch, vec!["A", "B"]);
}

#[test]
fn second_rebuild_with_nothing_new_queues_nothing() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.selected = Some("b1".into());
    state.bots.push(Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Builder".into(),
        ..Default::default()
    });
    let chat = state.chats.entry("s1".into()).or_default();
    chat.loaded = true;
    chat.transcript.messages.push(Message {
        id: "m1".into(),
        role: Role::Assistant,
        tool_calls: vec![ToolCall {
            id: "c1".into(),
            tool_name: "edit".into(),
            arguments: edit_args(1),
            result: Some("ok".into()),
            ..Default::default()
        }],
        ..Default::default()
    });

    state.diff_ui.cache.borrow_mut().stop_worker_for_tests();

    // First rebuild (turn is folded by default); open the turn so c1 is visible in rows.
    state.rebuild("s1");
    let fold = state.chats["s1"].rows.iter().find_map(|r| match &r.kind {
        crate::model::rows::RowKind::Turn { fold, .. } => Some(fold.clone()),
        _ => None,
    });
    if let Some(fold) = fold {
        state.toggle_turn(&fold);
    }
    let (_, prefetch) = state.diff_ui.cache.borrow().queue_ids_for_tests();
    assert_eq!(prefetch, vec!["c1"]);

    // Second rebuild with nothing new must not clone/re-queue c1.
    assert!(!state.diff_ui.cache.borrow().needs_prepare("c1"));
    state.rebuild("s1");
    let (urgent, prefetch) = state.diff_ui.cache.borrow().queue_ids_for_tests();
    assert!(urgent.is_empty());
    assert_eq!(prefetch, vec!["c1"]);

    // Once c1 finishes, a third rebuild queues nothing at all.
    state
        .diff_ui
        .cache
        .borrow_mut()
        .mark_finished_for_tests("c1");
    assert!(!state.diff_ui.cache.borrow().needs_prepare("c1"));
    state.rebuild("s1");
    let (urgent, prefetch) = state.diff_ui.cache.borrow().queue_ids_for_tests();
    assert!(urgent.is_empty());
    assert!(prefetch.is_empty());
}
