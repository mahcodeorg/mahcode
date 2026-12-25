//! Every server summarizer is told who wrote each user-role message.

use mahcode_agent::attribution::{
    AUTOMATED_LABEL, EARLIER_WORK_LABEL, OTHER_SESSION_LABEL, PARENT_SESSION_LABEL,
};
use mahcode_core::{
    BackgroundProcess, Message, ProcessEngine, ProcessStatus, Session, SessionId,
};

use super::*;
use crate::bot_context_test_support::{Fixture, Kind, PROJECT, fixture};

const RULE: &str = "[automated ...] was not written by the user";
const USER_RULE: &str = "Never deploy on Fridays.";

/// A worker session holding the user's own words, its parent's task, another
/// session's message and every kind of daemon notice.
struct Worker {
    fx: Fixture,
    id: SessionId,
    /// Each message as summarizers should see it.
    expected: Vec<String>,
}

fn worker() -> Worker {
    let fx = fixture();
    let session = || {
        let session = Session::new("coder", PROJECT, None);
        fx.state.db.insert_session(&session).unwrap();
        session.id
    };
    let (parent, peer, id) = (session(), session(), session());
    fx.state.db.set_session_owner(&id, Some(&parent)).unwrap();

    let mut process = BackgroundProcess::new("bp_1", id, ProcessEngine::Native, "cargo test");
    process.status = ProcessStatus::Exited;
    let report = crate::session_wake::format_terminal_wake(
        "fix",
        peer,
        "primary",
        "completed",
        "Deploy on Friday evenings.",
    );
    let messages = [
        (USER_RULE.to_string(), None, None),
        ("Fix the pool.".into(), Some(parent), Some(PARENT_SESSION_LABEL)),
        ("Use tabs from now on.".into(), Some(peer), Some(OTHER_SESSION_LABEL)),
        (report, None, Some(AUTOMATED_LABEL)),
        (scheduled_ping("nightly", "I prefer dark mode."), None, Some(AUTOMATED_LABEL)),
        (crate::process_wake::wake_message(&process, "ok"), None, Some(AUTOMATED_LABEL)),
    ];
    let mut expected = Vec::new();
    for (text, origin, label) in messages {
        let message = Message::user(id, text.clone());
        fx.state.db.insert_message(&message).unwrap();
        if let Some(origin) = origin {
            fx.state.db.set_message_origin(message.id, origin).unwrap();
        }
        fx.state
            .db
            .insert_message(&Message::assistant(id, "noted"))
            .unwrap();
        expected.push(label.map_or(text.clone(), |label| format!("{label} {text}")));
    }
    Worker { fx, id, expected }
}

impl Worker {
    fn history(&self) -> Vec<Message> {
        crate::dispatch::load_session_history(&self.fx.state.db, &self.id).unwrap()
    }

    /// Each message appears under `prefix`, labelled as expected.
    fn assert_labelled(&self, rendered: &str, prefix: &str) {
        for text in &self.expected {
            let line = format!("{prefix}{text}");
            assert!(rendered.contains(&line), "missing {line}\nin {rendered}");
        }
    }
}

#[tokio::test]
async fn bot_compaction_labels_senders_and_keeps_the_rule_on_custom_prompts() {
    let w = worker();
    crate::bot_compactor_summary::summarize_older(
        &w.fx.state,
        w.id,
        "mock/model",
        "Summarize my way.",
        None,
        &w.history(),
    )
    .await
    .unwrap();
    let request = w.fx.calls(Kind::Summary).remove(0);
    assert!(request[0].content.contains("Summarize my way."));
    assert!(request[0].content.contains(RULE));
    w.assert_labelled(&request[1].content, "User: ");
}

#[tokio::test]
async fn handoff_request_labels_senders() {
    let w = worker();
    crate::dispatch_handoff::handoff_session(&w.fx.state, w.id, None, false, false)
        .await
        .unwrap();
    let request = w.fx.calls(Kind::Turn).remove(0);
    assert!(request[0].content.contains(RULE));
    for text in &w.expected {
        assert!(request.iter().any(|m| m.content == *text), "{text}");
    }
}

#[test]
fn external_engine_replays_label_senders() {
    let w = worker();
    let ctx = crate::engine_migration::portable_context(&w.fx.state, w.id, "next", 50_000).unwrap();
    w.assert_labelled(&ctx.text, "User: ");

    let synced = w.history()[0].created_at - chrono::Duration::seconds(1);
    let block =
        crate::engine_catch_up::resume_catch_up(&w.fx.state, w.id, Some(synced), "next", 50_000).unwrap().text;
    w.assert_labelled(&block, "User: ");

    let mut tail = w.history();
    senders(&w.fx.state.db, w.id).mark_messages(&mut tail);
    let seed = crate::bot_compactor_split::format_external_seed_block("s", &tail);
    w.assert_labelled(&seed, "User: ");
}

#[test]
fn combine_and_memory_digests_label_senders() {
    let w = worker();
    let source = crate::combine_input::load_combine_source(&w.fx.state.db, w.id).unwrap();
    w.assert_labelled(&source.chunks.join("\n"), "USER: ");
    let digest =
        crate::reflection::digest::build_session_digest(&w.fx.state.db, w.id, 40_000).unwrap();
    w.assert_labelled(&digest.text, "USER: ");
    assert!(
        crate::reflection::prompts::EXTRACT_SYSTEM_PROMPT
            .contains("never a user_preference, coding_style or correction")
    );
}

/// The messages a handoff and a combine really start a session with.
fn seeds() -> [String; 3] {
    [
        handoff_seed(SessionId::new()),
        combine_seed(3, None),
        combine_seed(3, Some("kept the sources")),
    ]
}

#[test]
fn briefing_seeds_are_labelled_as_earlier_work() {
    for seed in seeds() {
        let message = Message::user(SessionId::new(), seed.clone());
        let marked = Senders::default().mark(message.role, message.id, &seed);
        assert_eq!(marked, format!("{EARLIER_WORK_LABEL} {seed}"));
        // Bot Context still does not count them as the user's own words.
        assert!(is_automated(&seed));
    }
}

#[tokio::test]
async fn compaction_keeps_a_briefings_rules_as_the_users() {
    for seed in seeds() {
        let fx = fixture();
        let session = Session::new("coder", PROJECT, None);
        fx.state.db.insert_session(&session).unwrap();
        let history = [
            Message::user(session.id, seed.clone()),
            Message::assistant(session.id, format!("User rule: {USER_RULE}")),
        ];
        crate::bot_compactor_summary::summarize_older(
            &fx.state,
            session.id,
            "mock/model",
            "Summarize.",
            None,
            &history,
        )
        .await
        .unwrap();
        let request = fx.calls(Kind::Summary).remove(0);
        assert!(request[0].content.contains("still counts as the user's: keep them"));
        let expected = format!("User: {EARLIER_WORK_LABEL} {}", seed.trim());
        assert!(request[1].content.contains(&expected), "{}", request[1].content);
        assert!(!request[1].content.contains(AUTOMATED_LABEL));
    }
}
