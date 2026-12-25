//! Unit tests for `engine_migration.rs`.

use chrono::Utc;
use mahcode_core::{MessageId, Role, SessionId};
use serde_json::json;

use super::{
    MigrationNotice, engine_display, migration_card_payloads,
    migration_notice, portable_context_from_records,
};
use crate::db::{MessageRecord, ToolCallRecord};
use crate::engine_switch::SwitchPlan;
use crate::engine_catch_up::catch_up_block;

fn msg(role: Role, content: &str) -> MessageRecord {
    MessageRecord {
        id: MessageId::new(),
        session_id: SessionId::new(),
        role,
        content: content.to_string(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
        tool_calls: Vec::new(),
    }
}

fn tool_call(message_id: MessageId, name: &str, arguments: serde_json::Value) -> ToolCallRecord {
    ToolCallRecord {
        id: format!("call-{}", uuid::Uuid::new_v4()),
        session_id: SessionId::new(),
        message_id: Some(message_id),
        tool_name: name.to_string(),
        arguments,
        result: Some("ok".to_string()),
        is_error: false,
        duration_ms: Some(10),
        created_at: Utc::now(),
    }
}

#[test]
fn empty_or_only_current_prompt_is_none() {
    assert!(portable_context_from_records(&[], &[], &Default::default(), "hi", 50_000).is_none());
    let only_current = [msg(Role::User, "hi")];
    assert!(portable_context_from_records(&only_current, &[], &Default::default(), "hi", 50_000).is_none());
}

#[test]
fn drops_system_tool_empty_and_compaction_continuation_rows() {
    let messages = [
        msg(Role::User, "first"),
        msg(Role::System, "internal system note"),
        msg(Role::Tool, "raw tool output"),
        msg(Role::Assistant, "   "),
        msg(
            Role::User,
            "Automatic context compaction occurred. Continue working.",
        ),
        msg(Role::Assistant, "second"),
    ];
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "now", 50_000).unwrap();
    assert!(!ctx.text.contains("internal system note"));
    assert!(!ctx.text.contains("raw tool output"));
    assert!(!ctx.text.contains("Automatic context compaction occurred."));
    assert!(ctx.text.contains("User: first\n\nAssistant: second\n\n"));
    assert_eq!(ctx.included, 2);
    assert_eq!(ctx.omitted, 0);
    assert!(!ctx.truncated);
}

#[test]
fn excludes_only_newest_occurrence_of_current_prompt() {
    let messages = [
        msg(Role::User, "again"),
        msg(Role::Assistant, "ok"),
        msg(Role::User, "again"),
    ];
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "again", 50_000).unwrap();
    assert_eq!(ctx.included, 2);
    assert_eq!(ctx.text.matches("User: again").count(), 1);
    assert!(ctx.text.contains("User: again\n\nAssistant: ok\n\n"));
}

#[test]
fn starts_at_last_checkpoint_and_strips_raw_marker() {
    let messages = [
        msg(Role::User, "ancient question"),
        msg(Role::Assistant, "ancient reply"),
        msg(
            Role::System,
            "<conversation-checkpoint>Old summary</conversation-checkpoint>",
        ),
        msg(Role::User, "mid question"),
        msg(
            Role::System,
            "<conversation-checkpoint>\nSummary of prior work.\n</conversation-checkpoint>",
        ),
        msg(Role::User, "recent question"),
        msg(Role::Assistant, "recent answer"),
    ];
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "next", 50_000).unwrap();
    assert!(!ctx.text.contains("ancient question"));
    assert!(!ctx.text.contains("mid question"));
    assert!(!ctx.text.contains("Old summary"));
    assert!(!ctx.text.contains("<conversation-checkpoint>"));
    assert!(!ctx.text.contains("</conversation-checkpoint>"));
    assert!(
        ctx.text
            .contains("[Earlier conversation summary]\nSummary of prior work.\n\n")
    );
    assert!(
        ctx.text
            .contains("User: recent question\n\nAssistant: recent answer\n\n")
    );
    assert_eq!(ctx.included, 2);
    assert!(!ctx.truncated);
}

#[test]
fn summarizes_tool_activity_with_more_count_and_no_tools_case() {
    let plain_assistant = msg(Role::Assistant, "No tools here.");
    let busy_assistant = msg(Role::Assistant, "I updated the code.");
    let tools = [
        tool_call(
            busy_assistant.id,
            "write",
            json!({"path": "crates/a/src/lib.rs"}),
        ),
        tool_call(busy_assistant.id, "shell", json!({"command": "cargo test"})),
        tool_call(busy_assistant.id, "read", json!({"filePath": "docs/x.md"})),
        tool_call(busy_assistant.id, "grep", json!({"pattern": "fn main"})),
        tool_call(busy_assistant.id, "status", json!({})),
        tool_call(busy_assistant.id, "check", json!({"unrelated": 1})),
    ];
    let messages = [
        msg(Role::User, "do it"),
        plain_assistant,
        busy_assistant,
    ];
    let ctx =
        portable_context_from_records(&messages, &tools, &Default::default(), "next", 50_000).unwrap();
    assert!(ctx.text.contains(
        "Assistant: No tools here.\n\nAssistant: I updated the code.\n\n[tools: write crates/a/src/lib.rs · shell \"cargo test\" · read docs/x.md · grep fn main · +2 more]\n\n"
    ));
}

#[test]
fn cap_keeps_newest_entries_and_reports_counts() {
    let messages = [
        msg(Role::User, "old message"),
        msg(Role::Assistant, "newer"),
        msg(Role::User, "newest"),
    ];
    // "Assistant: newer\n\n" (5 tokens) + "User: newest\n\n" (4) == 9.
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "prompt", 9).unwrap();
    assert_eq!(ctx.included, 2);
    assert_eq!(ctx.omitted, 1);
    assert!(ctx.truncated);
    assert!(!ctx.text.contains("old message"));
    assert!(
        ctx.text
            .contains("[earlier messages omitted]\n\nAssistant: newer\n\nUser: newest\n\n")
    );
}

#[test]
fn oversized_checkpoint_summary_truncates_from_start_with_ellipsis() {
    let long_summary = "A".repeat(800) + "TAIL";
    let messages = [
        msg(
            Role::System,
            &format!("<conversation-checkpoint>{long_summary}</conversation-checkpoint>"),
        ),
        msg(Role::User, "hi"),
    ];
    // Over 100 tokens, so the summary is condensed, keeping its end.
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "next", 100).unwrap();
    assert!(ctx.text.contains("[Earlier conversation summary]\n..."));
    assert!(ctx.text.contains("TAIL\n\n"));
}

#[test]
fn catch_up_block_preserves_exact_output_after_refactor() {
    let messages = [
        msg(Role::User, "old message"),
        msg(Role::Assistant, "newer"),
        msg(Role::User, "newest"),
    ];
    let block = catch_up_block(&messages, &Default::default(), "prompt", 9).unwrap();
    assert_eq!(
        block.text,
        "[mahcode: messages exchanged while another model was active in this session]\n\n[earlier messages omitted]\n\nAssistant: newer\n\nUser: newest\n\n[end of catch-up]\n\n"
    );
}

#[test]
fn engine_display_maps_known_keys_and_falls_back() {
    assert_eq!(engine_display("antigravity"), "Antigravity");
    assert_eq!(engine_display("claude_code"), "Claude Code");
    assert_eq!(engine_display("codex"), "Codex");
    assert_eq!(engine_display("native"), "mahcode");
    assert_eq!(engine_display("custom"), "custom");
}

#[test]
fn migration_notice_only_triggers_on_real_engine_switch_with_history() {
    let plan = SwitchPlan::default;
    assert!(migration_notice(None, "codex", None, 2, 0, true, plan()).is_none());
    assert!(migration_notice(Some("codex"), "codex", None, 2, 0, true, plan()).is_none());
    assert!(migration_notice(Some("claude_code"), "codex", None, 0, 0, false, plan()).is_none());
    let notice = migration_notice(Some("claude_code"), "codex", None, 5, 2, true, plan()).unwrap();
    assert_eq!((notice.from.as_str(), notice.to.as_str()), ("claude_code", "codex"));
    assert_eq!((notice.carried, notice.omitted), (5, 2));
}

#[test]
fn a_switch_card_is_one_short_line() {
    let silent = MigrationNotice {
        from: "claude_code".into(),
        to: "codex".into(),
        to_model: Some("GPT-5 (codex/gpt-5)".into()),
        carried: 4,
        omitted: 0,
        plan: SwitchPlan::default(),
    };
    let card = |notice: &MigrationNotice| -> serde_json::Value {
        serde_json::from_str(&migration_card_payloads(notice).1).unwrap()
    };
    let out = card(&silent);
    assert_eq!(out["headline"], "Switched to Codex");
    assert_eq!(out["strategy"], "as_is");
    assert_eq!(out["notes"].as_array().unwrap().len(), 0);

    let cut = MigrationNotice { omitted: 3, ..silent.clone() };
    assert_eq!(card(&cut)["headline"], "Switched to Codex · 3 older messages left out");

    let summarized = SwitchPlan { summarized_by: Some("Main".into()), ..Default::default() };
    let out = card(&MigrationNotice { plan: summarized, ..silent.clone() });
    assert_eq!(out["headline"], "Switched to Codex · earlier messages summarized");
    assert_eq!(out["method"], "bridged");

    let failed = SwitchPlan { summary_failed: true, ..Default::default() };
    let out = card(&MigrationNotice { plan: failed, omitted: 1, ..silent });
    assert_eq!(out["headline"], "Switched to Codex · summary failed, 1 older message left out");
}
