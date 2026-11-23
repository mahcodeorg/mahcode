use std::time::Instant;

use crate::app::{PendingAssistant, PendingTool};
use crate::widgets::{ToolCardState, ToolCardWidget};
use crate::{
    App, ChildSummaryMetadata, MarkdownRenderer, TranscriptItem, TuiTheme, TuiWsSender,
    WsServerMessage,
};
use mahcode_core::{MessageId, SessionId, SystemEvent, TokenUsage};

fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    TuiWsSender::test_new(tx)
}

#[test]
fn restoring_child_summary_creates_one_custom_card_and_reconciles_status() {
    let child_id = SessionId::new();
    let mut app = App::new();

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Add localStorage persistence".into()),
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Add localStorage persistence".into()),
    );

    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child_id].is_running);
    let cards = app
        .transcript
        .items()
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::Assistant { tools, .. } => Some(tools),
            _ => None,
        })
        .flatten()
        .filter(|tool| tool.subagent_session_id == Some(child_id))
        .collect::<Vec<_>>();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].subagent_name(), "typescript-coder");
    assert_eq!(
        cards[0].subagent_prompt(),
        Some("Add localStorage persistence")
    );
    assert!(cards[0].completed);
    assert!(!cards[0].is_error);
}

#[test]
fn newer_durable_running_status_resumes_cached_terminal_child_without_moving_card() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.transcript
        .push(TranscriptItem::User("before child".into()));
    app.restore_child_summary_with_status_timestamp(
        child_id,
        "coder".into(),
        "failed".into(),
        Some("Resume this work".into()),
        ChildSummaryMetadata {
            model_id: Some("provider/model".into()),
            elapsed: Some(std::time::Duration::from_secs(20)),
            status_updated_at: Some(1_000),
        },
    );
    app.transcript
        .push(TranscriptItem::User("after child".into()));

    app.restore_child_summary_with_status_timestamp(
        child_id,
        "coder".into(),
        "running".into(),
        Some("Resume this work".into()),
        ChildSummaryMetadata {
            model_id: None,
            elapsed: Some(std::time::Duration::from_secs(2)),
            status_updated_at: Some(2_000),
        },
    );

    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].status, "running");
    assert_eq!(app.transcript.items().len(), 3);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[1] else {
        panic!("the child card remains at its original transcript position");
    };
    assert_eq!(tools.len(), 1);
    assert!(!tools[0].completed);
    assert!(!tools[0].is_error);
    assert_eq!(tools[0].subagent_elapsed, None);
    assert!(tools[0].subagent_started_at.is_some());
    assert_eq!(
        tools[0].subagent_model_id.as_deref(),
        Some("provider/model")
    );
    assert!(app.subagent_views[&child_id].is_running);
    assert_eq!(app.subagent_views[&child_id].subagent_elapsed, None);
    assert_eq!(
        app.subagent_views[&child_id].model_id.as_deref(),
        Some("provider/model")
    );

    // A history response begun before the resume must not replace the newer
    // running generation with its terminal snapshot.
    app.restore_child_summary_with_status_timestamp(
        child_id,
        "coder".into(),
        "failed".into(),
        Some("Resume this work".into()),
        ChildSummaryMetadata {
            model_id: None,
            elapsed: Some(std::time::Duration::from_secs(20)),
            status_updated_at: Some(1_500),
        },
    );
    assert_eq!(app.subagents[0].status, "running");
    assert!(app.subagent_views[&child_id].is_running);
}

#[test]
fn restored_summary_links_unique_persisted_foreground_call_by_prompt() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let card = ToolCardState::subagent("typescript-coder", "Add localStorage persistence");
    let item_index = app.transcript.push(TranscriptItem::Assistant {
        content: "Delegating the work".into(),
        thinking: None,
        tools: vec![card.clone()],
        duration: Some(std::time::Duration::from_secs(1)),
    });

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Add localStorage persistence".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[item_index] else {
        panic!("original foreground tool row remains in place");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
    assert_eq!(app.subagents.len(), 1);
}

#[test]
fn restored_children_keep_spawn_order_when_catalog_metadata_arrives_in_reverse_order() {
    let first_id = SessionId::new();
    let second_id = SessionId::new();
    let mut app = App::new();
    app.transcript.push(TranscriptItem::Assistant {
        content: "Start both tasks".into(),
        thinking: None,
        tools: vec![
            ToolCardState::subagent("coder", "First task"),
            ToolCardState::subagent("coder", "Second task"),
        ],
        duration: None,
    });

    // Durable catalog delivery order must not affect the call order already
    // represented in the parent transcript.
    app.restore_child_summary(
        second_id,
        "coder".into(),
        "completed".into(),
        Some("Second task".into()),
    );
    app.restore_child_summary(
        first_id,
        "coder".into(),
        "completed".into(),
        Some("First task".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("delegation row remains first");
    };
    assert_eq!(tools[0].subagent_session_id, Some(first_id));
    assert_eq!(tools[1].subagent_session_id, Some(second_id));
}

#[test]
fn unmatched_restored_card_uses_synthetic_row_instead_of_false_delegation_anchor() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.transcript.push(TranscriptItem::Assistant {
        content: "Delegating another task".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("reviewer", "Review the change")],
        duration: Some(std::time::Duration::from_secs(1)),
    });
    app.transcript.push(TranscriptItem::Assistant {
        content: "The task is complete".into(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });

    app.restore_child_summary(
        child_id,
        "coder".into(),
        "completed".into(),
        Some("Build the feature".into()),
    );

    assert_eq!(app.transcript.items().len(), 3);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("delegation row remains in place");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, None);
    assert!(matches!(
        app.transcript.items().get(1),
        Some(TranscriptItem::Assistant { content, tools, .. })
            if content == "The task is complete" && tools.is_empty()
    ));
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[2] else {
        panic!("unmatched summary has its own synthetic row");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
}

#[test]
fn orphan_child_summaries_keep_catalog_order_in_independent_rows() {
    let first_id = SessionId::new();
    let second_id = SessionId::new();
    let mut app = App::new();
    app.transcript.push(TranscriptItem::Assistant {
        content: "A newer unrelated delegation".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("reviewer", "Review another change")],
        duration: None,
    });

    // There are no uniquely matchable historical calls for these catalog
    // entries, so each gets a separate row in the catalog's chronological order.
    app.restore_child_summary(
        first_id,
        "coder".into(),
        "completed".into(),
        Some("Earlier orphan task".into()),
    );
    app.restore_child_summary(
        second_id,
        "coder".into(),
        "running".into(),
        Some("Later orphan task".into()),
    );

    assert_eq!(app.transcript.items().len(), 3);
    for (index, expected_id) in [(1, first_id), (2, second_id)] {
        let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[index] else {
            panic!("orphan child has an assistant row");
        };
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].subagent_session_id, Some(expected_id));
    }
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("unrelated newer delegation remains unchanged");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, None);
}

#[test]
fn unmatched_completion_report_uses_synthetic_row_instead_of_false_anchor() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.transcript.push(TranscriptItem::Assistant {
        content: "Delegating another task".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("reviewer", "Review the change")],
        duration: Some(std::time::Duration::from_secs(1)),
    });
    app.transcript.push(TranscriptItem::Assistant {
        content: "The task is complete".into(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });

    app.reconcile_subagent_report(child_id, "coder".into(), "Feature completed".into(), true);

    assert_eq!(app.transcript.items().len(), 3);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("delegation row remains first");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, None);
    assert!(matches!(
        app.transcript.items().get(1),
        Some(TranscriptItem::Assistant { content, tools, .. })
            if content == "The task is complete" && tools.is_empty()
    ));
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[2] else {
        panic!("unmatched report has its own synthetic row");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert_eq!(tools[0].output.as_deref(), Some("Feature completed"));
}

#[test]
fn report_before_catalog_restoration_reuses_hydrated_spawn_card_without_duplication() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let spawn = ToolCardState::subagent("coder", "Implement localStorage persistence")
        .with_output(r#"{"status":"spawned","mode":"background"}"#);
    let row_index = app.transcript.push(TranscriptItem::Assistant {
        content: "I delegated the task".into(),
        thinking: None,
        tools: vec![spawn],
        duration: Some(std::time::Duration::from_secs(2)),
    });
    app.transcript.push(TranscriptItem::Assistant {
        content: "The child finished".into(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });

    // This is the durable-history path: the tool result omitted child ID,
    // while the separately persisted report and child catalog know it.
    app.reconcile_subagent_report(
        child_id,
        "coder".into(),
        "Persistence is complete".into(),
        true,
    );
    app.restore_child_summary_with_metadata(
        child_id,
        "coder".into(),
        "completed".into(),
        Some("Implement localStorage persistence".into()),
        Some("provider/model".into()),
        Some(std::time::Duration::from_secs(14)),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[row_index] else {
        panic!("the hydrated spawn call stays at its original row");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert_eq!(
        tools[0].subagent_prompt(),
        Some("Implement localStorage persistence")
    );
    assert!(tools[0].completed);
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, tools, .. })
            if content == "The child finished" && tools.is_empty()
    ));
}

#[test]
fn synthetic_report_keeps_live_delegation_row_unmodified_through_pending_refresh() {
    let child_id = SessionId::new();
    let parent_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    let row_index = app.transcript.push(TranscriptItem::Assistant {
        content: "delegating".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("reviewer", "Check the changes")],
        duration: None,
    });
    app.pending_assistant = Some(PendingAssistant {
        message_id,
        content: "delegating".into(),
        thinking: None,
        tools: vec![PendingTool {
            call_id: "review-call".into(),
            card: ToolCardState::subagent("reviewer", "Check the changes"),
        }],
        transcript_index: row_index,
        started_at: Instant::now(),
    });

    app.reconcile_subagent_report(child_id, "coder".into(), "Feature complete".into(), true);
    app.pending_assistant
        .as_mut()
        .unwrap()
        .content
        .push_str(" while another token arrives");
    app.refresh_pending();

    let TranscriptItem::Assistant { content, tools, .. } = &app.transcript.items()[row_index]
    else {
        panic!("live pending assistant remains at its row");
    };
    assert_eq!(content, "delegating while another token arrives");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, None);
    let Some(TranscriptItem::Assistant { tools, .. }) = app.transcript.items().get(row_index + 1)
    else {
        panic!("unmatched report remains in its own synthetic row");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert_eq!(tools[0].output.as_deref(), Some("Feature complete"));
}

#[test]
fn unmatched_catalog_child_stays_synthetic_instead_of_claiming_a_spawn_by_agent() {
    let parent_id = SessionId::new();
    let child_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    let earlier_index = app.transcript.push(TranscriptItem::Assistant {
        content: "older delegation".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("coder", "Earlier task")],
        duration: Some(std::time::Duration::from_secs(1)),
    });
    let pending_index = app.transcript.push(TranscriptItem::Assistant {
        content: "current delegation".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("coder", "Pending task")],
        duration: None,
    });
    app.pending_assistant = Some(PendingAssistant {
        message_id,
        content: "current delegation".into(),
        thinking: None,
        tools: vec![PendingTool {
            call_id: "pending-call".into(),
            card: ToolCardState::subagent("coder", "Pending task"),
        }],
        transcript_index: pending_index,
        started_at: Instant::now(),
    });

    // A provider title/prompt mismatch does not identify either spawn call.
    app.restore_child_summary(
        child_id,
        "coder".into(),
        "completed".into(),
        Some("Catalog task title".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[earlier_index] else {
        panic!("earlier persisted call is available");
    };
    assert_eq!(tools[0].subagent_session_id, None);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[pending_index] else {
        panic!("newer pending call stays at its row");
    };
    assert_eq!(tools[0].subagent_session_id, None);
    assert_eq!(
        app.pending_assistant.as_ref().unwrap().tools[0]
            .card
            .subagent_session_id,
        None
    );
    let TranscriptItem::Assistant { tools, .. } = app.transcript.items().last().unwrap() else {
        panic!("unmatched child gets a synthetic card row");
    };
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert_eq!(tools[0].subagent_prompt(), Some("Catalog task title"));
    assert!(tools[0].completed);
}

#[test]
fn older_unmatched_catalog_child_cannot_steal_newer_exact_spawn_card() {
    let older_child = SessionId::new();
    let newer_child = SessionId::new();
    let mut app = App::new();
    let newer_spawn_index = app.transcript.push(TranscriptItem::Assistant {
        content: "I started the latest worker".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("coder", "Newest exact task")],
        duration: None,
    });

    app.restore_child_summary(
        older_child,
        "coder".into(),
        "completed".into(),
        Some("Older task whose spawn is missing".into()),
    );
    app.restore_child_summary(
        newer_child,
        "coder".into(),
        "running".into(),
        Some("Newest exact task".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[newer_spawn_index] else {
        panic!("newer exact spawn keeps its original transcript row");
    };
    assert_eq!(tools[0].subagent_session_id, Some(newer_child));
    assert_eq!(tools[0].subagent_prompt(), Some("Newest exact task"));
    assert!(!tools[0].completed, "newer child remains running");

    let synthetic_older = app
        .transcript
        .items()
        .iter()
        .find_map(|item| {
            let TranscriptItem::Assistant { tools, .. } = item else {
                return None;
            };
            tools
                .iter()
                .find(|tool| tool.subagent_session_id == Some(older_child))
        })
        .expect("older unmatched child remains visible as a synthetic card");
    assert_eq!(
        synthetic_older.subagent_prompt(),
        Some("Older task whose spawn is missing")
    );
    assert!(
        synthetic_older.completed,
        "older child keeps completed status"
    );
    assert_eq!(app.subagents[0].session_id, older_child);
    assert_eq!(app.subagents[0].status, "completed");
    assert_eq!(app.subagents[1].session_id, newer_child);
    assert_eq!(app.subagents[1].status, "running");
}

#[test]
fn catalog_restore_updates_existing_older_child_without_claiming_same_prompt_pending_spawn() {
    let parent_id = SessionId::new();
    let child_a = SessionId::new();
    let message_id = MessageId::new();
    let task = "Implement the shared cache";
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    let mut older_card = ToolCardState::subagent("coder", task);
    older_card.subagent_session_id = Some(child_a);
    let older_index = app.transcript.push(TranscriptItem::Assistant {
        content: "I started the first worker".into(),
        thinking: None,
        tools: vec![older_card],
        duration: Some(std::time::Duration::from_secs(4)),
    });
    let newer_index = app.transcript.push(TranscriptItem::Assistant {
        content: "I started another worker".into(),
        thinking: None,
        tools: vec![ToolCardState::subagent("coder", task)],
        duration: None,
    });
    app.pending_assistant = Some(PendingAssistant {
        message_id,
        content: "I started another worker".into(),
        thinking: None,
        tools: vec![PendingTool {
            call_id: "newer-call".into(),
            card: ToolCardState::subagent("coder", task),
        }],
        transcript_index: newer_index,
        started_at: Instant::now(),
    });

    app.restore_child_summary_with_metadata(
        child_a,
        "coder".into(),
        "completed".into(),
        Some(task.into()),
        Some("provider/coder".into()),
        Some(std::time::Duration::from_secs(24)),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[older_index] else {
        panic!("existing older child remains in its original transcript row");
    };
    assert_eq!(tools[0].subagent_session_id, Some(child_a));
    assert!(tools[0].completed);
    assert_eq!(
        tools[0].subagent_model_id.as_deref(),
        Some("provider/coder")
    );
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[newer_index] else {
        panic!("newer pending delegation remains in its row");
    };
    assert_eq!(tools[0].subagent_session_id, None);
    assert_eq!(
        app.pending_assistant.as_ref().unwrap().tools[0]
            .card
            .subagent_session_id,
        None
    );
}

#[test]
fn session_snapshot_restore_keeps_child_card_order_and_is_idempotent() {
    let parent_id = SessionId::new();
    let first_id = SessionId::new();
    let second_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    let first = ToolCardState::subagent("coder", "First task");
    let mut second = ToolCardState::subagent("coder", "Second task");
    second.subagent_session_id = Some(second_id);
    let mut first = first;
    first.subagent_session_id = Some(first_id);
    app.transcript.push(TranscriptItem::Assistant {
        content: "Delegating".into(),
        thinking: None,
        tools: vec![first, second],
        duration: None,
    });
    app.subagents.push(crate::SubagentInfo {
        session_id: first_id,
        agent: "coder".into(),
        status: "running".into(),
    });
    app.save_live_session_view(parent_id);
    app.transcript.clear();

    assert!(app.restore_live_session_view(parent_id));
    app.restore_child_summary(
        second_id,
        "coder".into(),
        "completed".into(),
        Some("Second task".into()),
    );
    app.restore_child_summary(
        first_id,
        "coder".into(),
        "running".into(),
        Some("First task".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("snapshot restores original delegation row");
    };
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].subagent_session_id, Some(first_id));
    assert_eq!(tools[1].subagent_session_id, Some(second_id));
}

#[test]
fn restored_summary_links_call_when_child_title_falls_back_to_agent_name() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let card = ToolCardState::subagent("typescript-coder", "Add localStorage persistence");
    let item_index = app.transcript.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: Some(std::time::Duration::from_secs(1)),
    });

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("typescript-coder".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[item_index] else {
        panic!("original foreground tool row remains in place");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert!(tools[0].completed);
}

#[test]
fn stale_running_child_summary_does_not_regress_live_completion() {
    let child_id = SessionId::new();
    let mut app = App::new();

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Add localStorage persistence".into()),
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Add localStorage persistence".into()),
    );

    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child_id].is_running);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("child card exists");
    };
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
}

#[test]
fn authoritative_running_summary_advances_unknown_child_to_animated_state() {
    let child_id = SessionId::new();
    let mut app = App::new();

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "unknown".into(),
        Some("Add localStorage persistence".into()),
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Add localStorage persistence".into()),
    );

    assert_eq!(app.subagents[0].status, "running");
    assert!(app.subagent_views[&child_id].is_running);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("child card exists");
    };
    assert!(!tools[0].completed);
    assert!(!tools[0].is_error);
}

#[test]
fn authoritative_catalog_status_replaces_cold_unknown_marker_in_rendered_card() {
    for (status, expected_status, expected_marker) in [
        ("running", "Running", None),
        ("completed", "Completed", Some('✓')),
    ] {
        let child_id = SessionId::new();
        let mut app = App::new();
        let mut card =
            ToolCardState::subagent("coder", "Implement the task").with_unknown_subagent_status();
        card.arguments["mode"] = serde_json::Value::String("background".into());
        card.subagent_session_id = Some(child_id);
        app.transcript.push(TranscriptItem::Assistant {
            content: String::new(),
            thinking: None,
            tools: vec![card],
            duration: None,
        });

        app.restore_child_summary(
            child_id,
            "coder".into(),
            status.into(),
            Some("Implement the task".into()),
        );

        let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
            panic!("restored child keeps its transcript card");
        };
        let restored = &tools[0];
        assert!(!restored.subagent_status_unknown());
        let rendered = ToolCardWidget {
            state: restored,
            theme: &TuiTheme::dark(),
            renderer: &MarkdownRenderer::new(),
        }
        .render_lines(72)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        assert!(rendered.contains(expected_status), "{rendered}");
        assert!(!rendered.contains("Status unknown"), "{rendered}");
        if let Some(marker) = expected_marker {
            assert!(rendered.contains(marker), "{rendered}");
        } else {
            assert!(
                rendered.contains('◐')
                    || rendered.contains('◓')
                    || rendered.contains('◑')
                    || rendered.contains('◒'),
                "{rendered}"
            );
        }
    }
}

#[test]
fn durable_report_preserves_live_pending_assistant_and_settles_its_card() {
    let parent_id = SessionId::new();
    let child_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "Todo App Builder".into(),
        status: "running".into(),
    });
    app.subagent_views.entry(child_id).or_default().is_running = true;

    let mut card = ToolCardState::subagent("coder", "Implement the feature");
    card.subagent_session_id = Some(child_id);
    let transcript_index = app.transcript.push(TranscriptItem::Assistant {
        content: "Live assistant text".into(),
        thinking: None,
        tools: vec![card.clone()],
        duration: None,
    });
    app.pending_assistant = Some(PendingAssistant {
        message_id: MessageId::new(),
        content: "Live assistant text".into(),
        thinking: None,
        tools: vec![PendingTool {
            call_id: "child-call".into(),
            card,
        }],
        transcript_index,
        started_at: Instant::now(),
    });

    app.reconcile_subagent_report(child_id, "coder".into(), "Feature completed".into(), true);

    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].session_id, child_id);
    assert_eq!(app.subagents[0].agent, "Todo App Builder");
    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child_id].is_running);
    let Some(TranscriptItem::Assistant { content, tools, .. }) =
        app.transcript.items().get(transcript_index)
    else {
        panic!("live assistant row remains at its original index");
    };
    assert_eq!(content, "Live assistant text");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
    assert_eq!(
        app.pending_assistant.as_ref().unwrap().transcript_index,
        transcript_index
    );
}

#[test]
fn durable_success_replaces_unknown_cold_start_status_with_report_summary() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "Todo App Builder".into(),
        status: "unknown".into(),
    });
    let mut card =
        ToolCardState::subagent("coder", "Create a todo list").with_unknown_subagent_status();
    card.arguments["mode"] = serde_json::Value::String("background".into());
    card.subagent_session_id = Some(child_id);
    let transcript_index = app.transcript.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: None,
    });

    app.reconcile_subagent_report(child_id, "coder".into(), "Todo list completed".into(), true);

    assert_eq!(app.subagents[0].agent, "Todo App Builder");
    assert_eq!(app.subagents[0].status, "completed");
    let Some(TranscriptItem::Assistant { tools, .. }) =
        app.transcript.items().get(transcript_index)
    else {
        panic!("cold-start transcript row remains available");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].output.as_deref(), Some("Todo list completed"));
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
    assert!(!tools[0].subagent_status_unknown());
}

#[test]
fn durable_report_finalizes_live_child_stream_before_history_hydration() {
    let child_id = SessionId::new();
    let other_parent_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(other_parent_id);
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "running".into(),
    });
    app.subagent_views.entry(child_id).or_default().is_running = true;

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: child_id,
            message_id,
            delta: "streamed child output".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: child_id,
            message_id,
            call_id: "read-call".into(),
            tool_name: "read".into(),
            arguments: Some(serde_json::json!({"path": "src/lib.rs"})),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: child_id,
            message_id,
            call_id: "read-call".into(),
            is_error: false,
            output: Some("live tool output".into()),
            images: Vec::new(),
        }),
        &ws_sender(),
    );

    app.reconcile_subagent_report(
        child_id,
        "coder".into(),
        "Durable completion summary".into(),
        true,
    );

    let view = &app.subagent_views[&child_id];
    assert!(!view.is_running);
    assert!(view.pending_assistant.is_none());
    assert!(matches!(
        view.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, tools, .. })
            if content == "streamed child output"
                && tools.len() == 1
                && tools[0].output.as_deref() == Some("live tool output")
    ));

    assert!(app.hydrate_subagent_view(
        child_id,
        vec![
            TranscriptItem::User("persisted prompt".into()),
            TranscriptItem::Assistant {
                content: "persisted final output".into(),
                thinking: None,
                tools: Vec::new(),
                duration: None,
            },
        ],
        TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 2_000,
            output_tokens: 500,
            ..Default::default()
        },
        Some(2_000),
        Some("vendor/child-model".into()),
    ));
    let view = &app.subagent_views[&child_id];
    assert!(view.history_loaded);
    assert_eq!(view.token_usage.total(), 2_500);
    assert_eq!(view.current_prompt_input_tokens, Some(2_000));
    assert!(matches!(
        view.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, .. }) if content == "persisted final output"
    ));
}
