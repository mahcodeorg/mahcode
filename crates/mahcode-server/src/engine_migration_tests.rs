//! Unit tests for `engine_migration.rs`.

use chrono::Utc;
use mahcode_core::{MessageId, Role, SessionId};
use serde_json::json;

use super::{
    MIGRATION_MAX_CHARS, MigrationNotice, engine_display, migration_card_payloads,
    migration_notice, portable_context_from_records,
};
use crate::db::{MessageRecord, ToolCallRecord};
use crate::engine_bridge_summary::MigrationMethod;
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
    assert!(portable_context_from_records(&[], &[], &Default::default(), "hi", MIGRATION_MAX_CHARS).is_none());
    let only_current = [msg(Role::User, "hi")];
    assert!(portable_context_from_records(&only_current, &[], &Default::default(), "hi", MIGRATION_MAX_CHARS).is_none());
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
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "now", MIGRATION_MAX_CHARS).unwrap();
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
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "again", MIGRATION_MAX_CHARS).unwrap();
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
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "next", MIGRATION_MAX_CHARS).unwrap();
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
        portable_context_from_records(&messages, &tools, &Default::default(), "next", MIGRATION_MAX_CHARS).unwrap();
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
    // "Assistant: newer\n\n" (18) + "User: newest\n\n" (14) == 32.
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "prompt", 32).unwrap();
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
    let long_summary = "A".repeat(80) + "TAIL";
    let messages = [
        msg(
            Role::System,
            &format!("<conversation-checkpoint>{long_summary}</conversation-checkpoint>"),
        ),
        msg(Role::User, "hi"),
    ];
    // max_chars = 100 -> summary budget = 50 -> "..." + 47 chars ending with "TAIL"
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
    let block = catch_up_block(&messages, &Default::default(), "prompt", 32).unwrap();
    assert_eq!(
        block,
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
    use mahcode_core::MigrationStrategy;
    // Fresh session (last_engine = None) -> None
    assert!(migration_notice(None, "codex", None, 0, 0, false, MigrationMethod::Direct, None, MigrationStrategy::AsIs).is_none());
    assert!(migration_notice(None, "codex", None, 2, 0, true, MigrationMethod::Direct, None, MigrationStrategy::AsIs).is_none());
    // Same-engine second turn / same-engine model change -> None
    assert!(
        migration_notice(
            Some("codex"),
            "codex",
            Some("Codex".into()),
            2,
            0,
            true,
            MigrationMethod::Direct,
            None,
            MigrationStrategy::AsIs,
        )
        .is_none()
    );
    // Different engine without prior messages -> None
    assert!(
        migration_notice(
            Some("claude_code"),
            "codex",
            None,
            0,
            0,
            false,
            MigrationMethod::Direct,
            None,
            MigrationStrategy::AsIs,
        )
        .is_none()
    );
    // Real switch with history -> Some
    let notice = migration_notice(
        Some("claude_code"),
        "codex",
        Some("GPT-5 (codex/gpt-5)".into()),
        5,
        2,
        true,
        MigrationMethod::Bridged,
        Some("Main (wirellm/main)".into()),
        MigrationStrategy::Summarize,
    )
    .expect("migration notice should trigger");
    assert_eq!(notice.from, "claude_code");
    assert_eq!(notice.to, "codex");
    assert_eq!(notice.carried, 5);
    assert_eq!(notice.omitted, 2);
    assert_eq!(notice.method, MigrationMethod::Bridged);
    assert_eq!(notice.bridge_model.as_deref(), Some("Main (wirellm/main)"));
    assert_eq!(notice.strategy, MigrationStrategy::Summarize);
}

#[test]
fn migration_card_payloads_include_omitted_note_only_when_omitted() {
    use mahcode_core::MigrationStrategy;
    let full = MigrationNotice {
        from: "claude_code".into(),
        to: "codex".into(),
        to_model: Some("GPT-5 (codex/gpt-5)".into()),
        carried: 4,
        omitted: 0,
        method: MigrationMethod::Direct,
        bridge_model: None,
        strategy: MigrationStrategy::AsIs,
    };
    let (args, output_str) = migration_card_payloads(&full);
    assert_eq!(args["from"], "Claude Code");
    assert_eq!(args["to"], "Codex");
    assert_eq!(args["model"], "GPT-5 (codex/gpt-5)");
    let out: serde_json::Value = serde_json::from_str(&output_str).unwrap();
    assert_eq!(out["status"], "migrated");
    assert_eq!(out["headline"], "Migrating to Codex from Claude Code");
    assert_eq!(out["method"], "direct");
    assert_eq!(out["strategy"], "as_is");
    assert_eq!(out["carried"], 4);
    assert_eq!(out["omitted"], 0);
    assert_eq!(out["notes"].as_array().unwrap().len(), 1);

    let truncated = MigrationNotice {
        omitted: 3,
        ..full.clone()
    };
    let (_, trunc_output_str) = migration_card_payloads(&truncated);
    let trunc_out: serde_json::Value = serde_json::from_str(&trunc_output_str).unwrap();
    assert_eq!(trunc_out["method"], "direct");
    assert_eq!(trunc_out["strategy"], "as_is");
    let notes = trunc_out["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert!(notes[1].as_str().unwrap().contains("3 older messages did not fit"));

    let bridged = MigrationNotice {
        omitted: 3,
        method: MigrationMethod::Bridged,
        bridge_model: Some("Main (wirellm/main)".into()),
        ..full.clone()
    };
    let (_, bridged_output_str) = migration_card_payloads(&bridged);
    let bridged_out: serde_json::Value = serde_json::from_str(&bridged_output_str).unwrap();
    assert_eq!(bridged_out["method"], "bridged");
    let bridged_notes = bridged_out["notes"].as_array().unwrap();
    assert_eq!(bridged_notes.len(), 2);
    let note = bridged_notes[1].as_str().unwrap();
    assert!(note.contains("summarized by Main (wirellm/main)"));
    assert!(note.contains("3 older messages"));

    let fresh = MigrationNotice {
        carried: 0,
        omitted: 0,
        strategy: MigrationStrategy::Fresh,
        ..full.clone()
    };
    let (_, fresh_output_str) = migration_card_payloads(&fresh);
    let fresh_out: serde_json::Value = serde_json::from_str(&fresh_output_str).unwrap();
    assert_eq!(fresh_out["strategy"], "fresh");
    assert_eq!(fresh_out["carried"], 0);
    assert_eq!(fresh_out["omitted"], 0);
    let fresh_notes = fresh_out["notes"].as_array().unwrap();
    assert_eq!(fresh_notes.len(), 2);
    assert!(fresh_notes[1].as_str().unwrap().contains("not carried over"));

    let summarized = MigrationNotice {
        carried: 1,
        omitted: 0,
        strategy: MigrationStrategy::Summarize,
        bridge_model: Some("Main (wirellm/main)".into()),
        ..full
    };
    let (_, sum_output_str) = migration_card_payloads(&summarized);
    let sum_out: serde_json::Value = serde_json::from_str(&sum_output_str).unwrap();
    assert_eq!(sum_out["strategy"], "summarize");
    assert_eq!(sum_out["summary_model"], "Main (wirellm/main)");
    assert_eq!(
        sum_out["headline"],
        "Summarizing with Main (wirellm/main) and migrating to Codex from Claude Code"
    );
    let sum_notes = sum_out["notes"].as_array().unwrap();
    assert_eq!(sum_notes.len(), 2);
    assert!(sum_notes[1].as_str().unwrap().contains("summarized by Main (wirellm/main)"));
}
