use std::collections::HashSet;

use mahcode_agent::runner::EPHEMERAL_CONTINUATION;
use mahcode_core::{BackgroundProcess, Message, ProcessEngine, ProcessStatus, SessionId};

use super::*;

fn process() -> BackgroundProcess {
    let mut process = BackgroundProcess::new(
        "bp_1",
        SessionId::new(),
        ProcessEngine::Native,
        "cargo test",
    );
    process.status = ProcessStatus::Exited;
    process.exit_code = Some(0);
    process
}

/// Every user-role message mahcode writes, built by its real producer.
fn produced() -> Vec<String> {
    let worker = SessionId::new();
    vec![
        crate::session_wake::format_terminal_wake(
            "fix",
            worker,
            "primary",
            "completed",
            "I prefer tabs",
        ),
        crate::session_wake::format_terminal_wake("fix \"q\"", worker, "ws", "failed", ""),
        crate::session_wake::format_attention_wake("fix", worker, "question", "Which port?"),
        crate::process_wake::wake_message(&process(), "ok\n"),
        scheduled_ping("nightly", "Always use dark mode."),
        handoff_seed(SessionId::new()),
        combine_seed(3, None),
        combine_seed(3, Some("kept the sources")),
        EPHEMERAL_CONTINUATION.to_string(),
    ]
}

#[test]
fn produced_messages_are_automated() {
    for message in produced() {
        assert!(is_automated(&message), "{message}");
    }
}

#[test]
fn typed_messages_are_not_automated() {
    for message in [
        "Always deploy on Friday.",
        "[worker] the pool needs tuning",
        "[urgent] restart it",
        "The handoff went fine.",
    ] {
        assert!(!is_automated(message), "{message}");
    }
}

#[test]
fn produced_messages_are_not_the_users_words() {
    let session = SessionId::new();
    let history = produced()
        .into_iter()
        .chain(["Always deploy on Friday.".to_string()])
        .map(|text| Message::user(session, text))
        .collect();
    let sources = crate::bot_context_extract::sources(history, &HashSet::new());
    let real: Vec<&str> = sources
        .iter()
        .filter(|s| s.real_user)
        .map(|s| s.content.as_str())
        .collect();
    assert_eq!(real, ["Always deploy on Friday."]);
}
