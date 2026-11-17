use mahcode_core::{ProcessEngine, ProcessStatus, SessionId};

use super::*;

const NOTICE_TEXT: &str = "Created At: 2026-11-16T20:46:59+02:00\n\
Tool is running as a background task with task id: 062604b3-2bc6-4772-bef4-0ebe825e86ea/task-12\n\
Task Description: cd /Users/nc/work/mahcode/frontend && VITE_DEV_PROXY_TARGET=http://127.0.0.1:4040 npm run dev\n\
Task logs are available at: file:///Users/nc/.gemini/antigravity-cli/brain/062604b3-2bc6-4772-bef4-0ebe825e86ea/.system_generated/tasks/task-12.log\n\
Log output:\n\
...\n";

const COMPLETION_TEXT: &str = "[Message] timestamp=2026-11-16T20:09:45Z \
sender=062604b3-2bc6-4772-bef4-0ebe825e86ea/task-229 priority=MESSAGE_PRIORITY_HIGH content=Task id \
\"062604b3-2bc6-4772-bef4-0ebe825e86ea/task-229\" finished with result:\n...\nCommand exited with code 0.\n...\n";

const RESTART_NOTICE: &str = "[Message] timestamp=2026-11-16T20:00:00Z sender=system \
priority=MESSAGE_PRIORITY_LOW content=[Notice] All your subagents and background tasks have been stopped \
due to server restart.";

#[test]
fn parse_task_notice_extracts_task_id_description_and_log_path() {
    let notice = parse_task_notice(NOTICE_TEXT).unwrap();
    assert_eq!(
        notice.full_task_id,
        "062604b3-2bc6-4772-bef4-0ebe825e86ea/task-12"
    );
    assert_eq!(
        notice.description,
        "cd /Users/nc/work/mahcode/frontend && VITE_DEV_PROXY_TARGET=http://127.0.0.1:4040 npm run dev"
    );
    assert_eq!(
        notice.log_path,
        std::path::PathBuf::from(
            "/Users/nc/.gemini/antigravity-cli/brain/062604b3-2bc6-4772-bef4-0ebe825e86ea/.system_generated/tasks/task-12.log"
        )
    );
}

#[test]
fn parse_task_notice_none_for_plain_text() {
    assert!(parse_task_notice("just some ordinary output").is_none());
}

#[test]
fn parse_task_completions_matches_sender_and_exit_code() {
    let completions = parse_task_completions(COMPLETION_TEXT);
    assert_eq!(completions.len(), 1);
    assert_eq!(
        completions[0].full_task_id,
        "062604b3-2bc6-4772-bef4-0ebe825e86ea/task-229"
    );
    assert_eq!(completions[0].exit_code, Some(0));
}

#[test]
fn parse_task_completions_ignores_non_task_senders() {
    let text = "sender=system priority=... content=hello\n";
    assert!(parse_task_completions(text).is_empty());
}

#[test]
fn parse_task_completions_exit_code_may_be_absent() {
    let text = "[Message] timestamp=2026-11-16T20:09:45Z \
sender=062604b3-2bc6-4772-bef4-0ebe825e86ea/task-5 priority=MESSAGE_PRIORITY_HIGH content=Task id \
\"062604b3-2bc6-4772-bef4-0ebe825e86ea/task-5\" finished with result:\n...\n";
    let completions = parse_task_completions(text);
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].exit_code, None);
}

#[test]
fn is_restart_notice_detects_restart() {
    assert!(is_restart_notice(RESTART_NOTICE));
    assert!(!is_restart_notice(COMPLETION_TEXT));
    assert!(!is_restart_notice("some other text"));
}

#[test]
fn process_id_for_is_stable_and_unique() {
    let id = process_id_for("062604b3-2bc6-4772-bef4-0ebe825e86ea/task-12");
    assert_eq!(id, "agy-062604b3-task-12");
    let id2 = process_id_for("062604b3-2bc6-4772-bef4-0ebe825e86ea/task-229");
    assert_eq!(id2, "agy-062604b3-task-229");
    let other = process_id_for("11111111-2bc6-4772-bef4-0ebe825e86ea/task-12");
    assert_ne!(id, other);
}

#[test]
fn register_from_tool_output_registers_and_watches_log() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let args = serde_json::json!({
        "command": "cd /Users/nc/work/mahcode/frontend && npm run dev",
        "Cwd": "/Users/nc/work/mahcode/frontend",
    });
    let record =
        register_from_tool_output(&host, session, Some("call_123"), &args, NOTICE_TEXT).unwrap();

    let id = process_id_for("062604b3-2bc6-4772-bef4-0ebe825e86ea/task-12");
    assert_eq!(record.id, id);
    assert_eq!(record.session_id, session);
    assert_eq!(record.engine, ProcessEngine::Antigravity);
    assert_eq!(
        record.command,
        "cd /Users/nc/work/mahcode/frontend && VITE_DEV_PROXY_TARGET=http://127.0.0.1:4040 npm run dev"
    );
    assert_eq!(
        record.cwd.as_deref(),
        Some("/Users/nc/work/mahcode/frontend")
    );
    assert_eq!(record.tool_call_id.as_deref(), Some("call_123"));
    assert!(record.is_running());

    // Re-registering the same task is a no-op.
    let again = register_from_tool_output(&host, session, None, &args, NOTICE_TEXT);
    assert!(again.is_none());

    let stored = host.get(&id).unwrap();
    assert_eq!(stored.log_path, record.log_path);
}

#[test]
fn apply_task_messages_finishes_completed_task() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();

    let notice_229 = NOTICE_TEXT.replace("task-12", "task-229");
    let args = serde_json::json!({"command": "npm run dev"});
    let record = register_from_tool_output(&host, session, None, &args, &notice_229).unwrap();

    apply_task_messages(&host, session, COMPLETION_TEXT);

    let stored = host.get(&record.id).unwrap();
    assert_eq!(stored.status, ProcessStatus::Exited);
    assert_eq!(stored.exit_code, Some(0));
}

#[test]
fn apply_task_messages_restart_finishes_running_ag_tasks_as_lost() {
    let host = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session = SessionId::new();
    let other = SessionId::new();

    let args = serde_json::json!({"command": "npm run dev"});
    let running = register_from_tool_output(&host, session, None, &args, NOTICE_TEXT).unwrap();
    let notice_229 = NOTICE_TEXT.replace("task-12", "task-229");
    let other_session_task =
        register_from_tool_output(&host, other, None, &args, &notice_229).unwrap();

    apply_task_messages(&host, session, RESTART_NOTICE);

    let stored = host.get(&running.id).unwrap();
    assert_eq!(stored.status, ProcessStatus::Lost);
    assert_eq!(stored.exit_code, None);

    // The other session's task is untouched.
    let other_stored = host.get(&other_session_task.id).unwrap();
    assert_eq!(other_stored.status, ProcessStatus::Running);
}

#[test]
fn log_path_comes_from_the_logs_label_not_other_file_urls() {
    let text = "See file:///tmp/other.txt first\n\
Tool is running as a background task with task id: abcdef12-0000/task-7\n\
Task Description: sleep 100\n\
Task logs are available at: file:///tmp/brain/tasks/task-7.log\n";
    let notice = parse_task_notice(text).expect("notice");
    assert_eq!(notice.log_path, PathBuf::from("/tmp/brain/tasks/task-7.log"));
}

#[test]
fn exit_code_is_scoped_to_its_own_message() {
    let text = "[Message] sender=abcdef12-0000/task-1 priority=X content=Task id \"abcdef12-0000/task-1\" finished with result:\nno code here\n\
[Message] sender=abcdef12-0000/task-2 priority=X content=Task id \"abcdef12-0000/task-2\" finished with result:\nCommand exited with code 3.\n";
    let done = parse_task_completions(text);
    assert_eq!(done.len(), 2);
    assert_eq!(done[0].exit_code, None);
    assert_eq!(done[1].exit_code, Some(3));
}

#[test]
fn registration_starts_log_watching() {
    let registry = crate::process_registry::ProcessRegistry::in_memory_for_tests();
    let session_id = SessionId::new();
    let text = "Tool is running as a background task with task id: abcdef12-0000/task-9\n\
Task Description: sleep 1\n\
Task logs are available at: file:///tmp/does-not-matter/task-9.log\n";
    let process = register_from_tool_output(&registry, session_id, Some("call-1"), &serde_json::json!({}), text)
        .expect("registered");
    assert!(registry.is_watching(&process.id), "watch_log should be attached");
}
