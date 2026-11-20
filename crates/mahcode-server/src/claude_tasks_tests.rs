use mahcode_core::{ProcessEngine, ProcessStatus, SessionId};

use super::*;

const BACKGROUND_SHELL_RESULT: &str = "Command running in background with ID: bt1vfoklo. Output is being written to: /private/tmp/claude-501/-Users-nc-work-llm-trading/f199aa2f-2db5-4c8a-8545-aa6d9fb7cd91/tasks/bt1vfoklo.output. You will be notified when it completes. To check interim output, use Read on that file path.";

const SUMMARY_EXIT_0: &str = "Background command \"sleep 100\" completed (exit code 0)";
const SUMMARY_EXIT_2: &str = "Background command \"ls /nope\" failed (exit code 2)";
const SUMMARY_NO_CODE: &str = "Background command \"sleep 100\" finished";

#[test]
fn parse_background_shell_extracts_id_and_path() {
    let notice = parse_background_shell(BACKGROUND_SHELL_RESULT).expect("notice");
    assert_eq!(notice.shell_id, "bt1vfoklo");
    assert_eq!(
        notice.output_path,
        std::path::PathBuf::from(
            "/private/tmp/claude-501/-Users-nc-work-llm-trading/f199aa2f-2db5-4c8a-8545-aa6d9fb7cd91/tasks/bt1vfoklo.output"
        )
    );
}

#[test]
fn parse_background_shell_none_for_plain_text() {
    assert!(parse_background_shell("just some ordinary output").is_none());
}

#[test]
fn parse_background_shell_ignores_notice_quoted_mid_output() {
    let text = "//! A Bash call with `run_in_background: true` emits a tool result like:\n//!\n//! ```text\n//! Command running in background with ID: bt1vfoklo. Output is being written to:\n";
    assert!(parse_background_shell(text).is_none());
}

#[test]
fn parse_background_shell_rejects_placeholder_id() {
    let text = "Command running in background with ID: <id>. Output is being written to: <path>";
    assert!(parse_background_shell(text).is_none());
}

#[test]
fn parse_background_shell_accepts_leading_whitespace() {
    let text = format!("\n  {BACKGROUND_SHELL_RESULT}");
    let notice = parse_background_shell(&text).expect("notice");
    assert_eq!(notice.shell_id, "bt1vfoklo");
}

#[test]
fn register_from_tool_result_ignores_foreground_output_quoting_notice() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();
    let args = serde_json::json!({"command": "grep -n claude_tasks docs/STATE.md"});
    let text = "137:- `claude_tasks.rs`: parses `Command running in background with ID: <id>. Output is being written to: <path>`";
    assert!(register_from_tool_result(&host, session, "call_fg", &args, text).is_none());
    assert!(host.list(session).is_empty());
}

#[test]
fn parse_exit_code_matches_completed_failed_and_absent() {
    assert_eq!(parse_exit_code(SUMMARY_EXIT_0), Some(0));
    assert_eq!(parse_exit_code(SUMMARY_EXIT_2), Some(2));
    assert_eq!(parse_exit_code(SUMMARY_NO_CODE), None);
}

#[test]
fn process_id_for_is_stable() {
    assert_eq!(process_id_for("bt1vfoklo"), "cc-bt1vfoklo");
    assert_ne!(process_id_for("bt1vfoklo"), process_id_for("bt2vfoklo"));
}

#[test]
fn register_from_tool_result_registers_and_watches_log() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({
        "command": "sleep 100",
        "description": "Long running sleep",
    });
    let record = register_from_tool_result(&host, session, "call_123", &args, BACKGROUND_SHELL_RESULT)
        .expect("registered");

    let id = process_id_for("bt1vfoklo");
    assert_eq!(record.id, id);
    assert_eq!(record.session_id, session);
    assert_eq!(record.engine, ProcessEngine::ClaudeCode);
    assert!(!record.killable, "engine processes are not killable");
    assert_eq!(record.command, "sleep 100");
    assert_eq!(
        record.log_path,
        std::path::PathBuf::from(
            "/private/tmp/claude-501/-Users-nc-work-llm-trading/f199aa2f-2db5-4c8a-8545-aa6d9fb7cd91/tasks/bt1vfoklo.output"
        )
    );
    assert_eq!(record.tool_call_id.as_deref(), Some("call_123"));
    assert!(record.is_running());

    // Re-registering the same shell is a no-op.
    let again = register_from_tool_result(&host, session, "call_123", &args, BACKGROUND_SHELL_RESULT);
    assert!(again.is_none());

    let stored = host.get(&id).unwrap();
    assert_eq!(stored.log_path, record.log_path);
    assert!(host.is_watching(&id), "watch_log should be attached");
}

#[test]
fn register_from_tool_result_falls_back_to_description() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({
        "description": "run the tests",
    });
    let record = register_from_tool_result(&host, session, "call_9", &args, BACKGROUND_SHELL_RESULT)
        .expect("registered");
    assert_eq!(record.command, "run the tests");
}

#[test]
fn finish_from_notification_completes_with_exit_code() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({"command": "sleep 100"});
    let record = register_from_tool_result(&host, session, "call_1", &args, BACKGROUND_SHELL_RESULT)
        .expect("registered");

    let matched = finish_from_notification(&host, session, "call_1", "completed", Some(SUMMARY_EXIT_0));
    assert!(matched);
    let stored = host.get(&record.id).unwrap();
    assert_eq!(stored.status, ProcessStatus::Exited);
    assert_eq!(stored.exit_code, Some(0));
}

#[test]
fn finish_from_notification_failed_without_code_is_exited_none() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({"command": "sleep 100"});
    let record = register_from_tool_result(&host, session, "call_2", &args, BACKGROUND_SHELL_RESULT)
        .expect("registered");

    let matched = finish_from_notification(&host, session, "call_2", "failed", Some(SUMMARY_NO_CODE));
    assert!(matched);
    let stored = host.get(&record.id).unwrap();
    assert_eq!(stored.status, ProcessStatus::Exited);
    assert_eq!(stored.exit_code, None);
}

#[test]
fn finish_from_notification_killed_is_killed() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({"command": "sleep 100"});
    let record = register_from_tool_result(&host, session, "call_3", &args, BACKGROUND_SHELL_RESULT)
        .expect("registered");

    let matched = finish_from_notification(&host, session, "call_3", "killed", None);
    assert!(matched);
    let stored = host.get(&record.id).unwrap();
    assert_eq!(stored.status, ProcessStatus::Killed);
    assert_eq!(stored.exit_code, None);
}

#[test]
fn finish_from_notification_misses_unknown_call_id() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let matched = finish_from_notification(&host, session, "no_such_call", "completed", None);
    assert!(!matched);
}

#[test]
fn finish_from_notification_only_matches_matching_call_id() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({"command": "sleep 100"});
    register_from_tool_result(&host, session, "call_a", &args, BACKGROUND_SHELL_RESULT).unwrap();

    // A different call id (a subagent) must not finish this shell.
    let matched = finish_from_notification(&host, session, "call_b", "completed", None);
    assert!(!matched);
    let stored = host.get(&process_id_for("bt1vfoklo")).unwrap();
    assert!(stored.is_running());
}

#[test]
fn unknown_status_on_a_known_shell_is_still_consumed() {
    let registry = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session_id = SessionId::new();
    let text = "Command running in background with ID: zz9. Output is being written to: /tmp/zz9.output. You will be notified when it completes.";
    register_from_tool_result(&registry, session_id, "call-zz9", &serde_json::json!({"command": "sleep 9"}), text)
        .expect("registered");
    assert!(finish_from_notification(&registry, session_id, "call-zz9", "weird", None));
    let process = registry.get("cc-zz9").expect("process");
    assert_eq!(process.status, ProcessStatus::Exited);
    assert_eq!(process.exit_code, None);
    assert!(!finish_from_notification(&registry, session_id, "call-unrelated", "completed", None));
}
