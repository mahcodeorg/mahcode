//! Switching a chat between engines: when it is silent, when it asks, what is
//! carried, and what happens around the summary.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{Message, MessageId, MigrationStrategy, Session, SessionId, SystemEvent};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use super::*;
use crate::bot_context_test_support::{Fixture, Kind, PROJECT, fixture};
use crate::db_bots::BotCheckpointRecord;
use crate::routes::ConfiguredModel;

const CLAUDE: &str = "claude-code/opus";
const NATIVE_MODEL: &str = "mock/model";

/// A chat that last ran on `engine`, with `turns` of `chars` each.
fn chat(fx: &Fixture, engine: &str, turns: usize, chars: usize) -> SessionId {
    let session = Session::new("coder", PROJECT, None);
    let id = session.id;
    fx.state.db.insert_session(&session).unwrap();
    for turn in 0..turns {
        say(fx, id, &format!("q{turn} {}", "x".repeat(chars / 2)), &format!("a{turn} {}", "y".repeat(chars / 2)));
    }
    fx.state.db.set_last_engine(&id, engine).unwrap();
    id
}

fn say(fx: &Fixture, id: SessionId, user: &str, assistant: &str) {
    fx.state.db.insert_message(&Message::user(id, user)).unwrap();
    fx.state.db.insert_message(&Message::assistant(id, assistant)).unwrap();
}

fn record(fx: &Fixture, id: SessionId) -> SessionRecord {
    fx.state.db.get_session(&id).unwrap().unwrap()
}

fn measure(fx: &Fixture, id: SessionId, model: &str) -> Option<Assessment> {
    assess(&fx.state, &record(fx, id), model, "", 0)
}

fn small_window(fx: &mut Fixture, tokens: u64) {
    fx.state.models.insert(
        "mock/small".into(),
        ConfiguredModel { name: None, context_window_tokens: Some(tokens), vision: None },
    );
}

fn requests(fx: &Fixture, kind: Kind) -> usize {
    fx.model.requests.lock().unwrap().iter().filter(|(k, _)| *k == kind).count()
}

fn texts(fx: &Fixture, id: SessionId) -> Vec<String> {
    fx.state.db.list_messages(&id).unwrap().into_iter().map(|m| m.content).collect()
}

fn card(fx: &Fixture, id: SessionId) -> String {
    let calls = fx.state.db.list_tool_calls(&id).unwrap();
    let card = calls.iter().find(|c| c.tool_name == "session_migration").expect("switch card");
    let output: serde_json::Value = serde_json::from_str(card.result.as_deref().unwrap()).unwrap();
    output["headline"].as_str().unwrap().to_string()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out: {what}");
}

/// Send like the websocket does, to the native model.
fn send(fx: &Fixture, id: SessionId, text: &str) -> JoinHandle<()> {
    send_to(fx, id, text, NATIVE_MODEL)
}

fn send_to(fx: &Fixture, id: SessionId, text: &str, model: &'static str) -> JoinHandle<()> {
    let messages = vec![(text.to_string(), Some(MessageId::new()))];
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&fx.state.db, id);
    ticket.hold(&fx.state, &messages, Some(model), None, None);
    let state = fx.state.clone();
    tokio::spawn(async move {
        crate::turn_queue::dispatch_turn_queued(
            state, id, messages, Some(model.into()), None, None, ticket,
        )
        .await;
    })
}

fn waiting(fx: &Fixture, id: SessionId) -> Vec<String> {
    crate::held_messages::waiting_list(&fx.state, id).into_iter().map(|m| m.content).collect()
}

/// A large chat leaving Claude Code, with its summary held at the gate.
fn gated(fx: &Fixture) -> (SessionId, Arc<Semaphore>) {
    let id = chat(fx, "claude_code", 10, 24_000);
    fx.state.db.set_preference(&choice_key(id), "native:summarize").unwrap();
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.summary_gate.lock().unwrap() = Some(gate.clone());
    (id, gate)
}

#[test]
fn tokens_are_not_undercounted_for_other_scripts() {
    assert_eq!(estimate_tokens(&"a".repeat(400)), 100);
    assert_eq!(estimate_tokens(&"ж".repeat(400)), 200);
    assert_eq!(estimate_tokens(&"中".repeat(400)), 400);
}

#[test]
fn the_question_starts_at_the_limit() {
    let fx = fixture();
    // Entries are "User: …\n\n" and "Assistant: …\n\n": 200,000 characters are 50,000 tokens.
    let under = chat(&fx, "native", 10, 19_900);
    let over = chat(&fx, "native", 10, 20_000);
    let small = measure(&fx, under, CLAUDE).unwrap();
    assert!(!small.too_large(), "{small:?}");
    assert_eq!((small.messages, small.carried, small.omitted), (20, 20, 0));
    let large = measure(&fx, over, CLAUDE).unwrap();
    assert!(large.too_large(), "{large:?}");
    assert!(large.omitted > 0 && large.carried + large.omitted == 20);
}

#[test]
fn russian_and_chinese_under_the_limit_are_carried_whole() {
    let fx = fixture();
    let id = chat(&fx, "native", 0, 0);
    // 40,000 tokens in well over the 60,000 characters "as is" used to keep.
    say(&fx, id, &format!("НАЧАЛО {}", "привет ".repeat(9_000)), &"数据库迁移。".repeat(2_500));
    say(&fx, id, "конец 结束", "ok");
    let found = measure(&fx, id, CLAUDE).unwrap();
    assert!(!found.too_large(), "{found:?}");
    let first = crate::engine_first_message::first_message_with_note(
        &fx.state, id, ExternalEngineKind::ClaudeCode, "next", false, found.budget,
    );
    assert_eq!((first.carried, first.omitted), (4, 0));
    assert!(first.prompt.contains("НАЧАЛО") && first.prompt.contains("конец 结束"));
    assert_eq!(first.prompt.matches("数据库迁移。").count(), 2_500);
    assert!(first.prompt.len() > 128 * 1024, "{}", first.prompt.len());
}

#[test]
fn a_just_compacted_chat_is_small() {
    let fx = fixture();
    let id = chat(&fx, "native", 10, 30_000);
    assert!(measure(&fx, id, CLAUDE).unwrap().too_large());
    say(&fx, id, "latest question", "latest answer");
    let tail = fx.state.db.list_messages(&id).unwrap();
    let tail = tail[tail.len() - 2].id;
    let divider = fx
        .state
        .db
        .insert_message(&Message::system(id, "[mahcode:bot-checkpoint] compacted"))
        .unwrap();
    fx.state
        .db
        .insert_bot_checkpoint(&BotCheckpointRecord {
            id: "cp".into(),
            bot_id: None,
            session_id: id,
            summary: "We shipped the release.".into(),
            tail_start_message_id: Some(tail.to_string()),
            divider_message_id: Some(divider.to_string()),
            compactor_model: NATIVE_MODEL.into(),
            context_tokens_before: None,
            pending_external_seed: true,
            created_at: Utc::now().timestamp_millis(),
        })
        .unwrap();
    let found = measure(&fx, id, CLAUDE).unwrap();
    assert!(!found.too_large(), "{found:?}");
    assert!(found.tokens < 1_000);
}

#[test]
fn going_back_counts_only_what_the_engine_missed() {
    let fx = fixture();
    let id = chat(&fx, "native", 10, 30_000);
    fx.state.db.bind_engine_conversation(&id, "claude_code", "conv").unwrap();
    fx.state.db.establish_engine_identity(&id, "claude_code", CLAUDE).unwrap();
    say(&fx, id, "missed question", "missed answer");
    let found = measure(&fx, id, CLAUDE).unwrap();
    assert!(!found.too_large(), "{found:?}");
    assert_eq!((found.messages, found.omitted), (2, 0));
    // Nothing missed, or the same engine: not a switch worth asking about.
    fx.state.db.set_last_engine(&id, "claude_code").unwrap();
    assert_eq!(measure(&fx, id, CLAUDE), None);
}

#[test]
fn a_small_window_makes_a_chat_large() {
    let mut fx = fixture();
    small_window(&mut fx, 10_000);
    let id = chat(&fx, "claude_code", 4, 8_000);
    assert!(!measure(&fx, id, NATIVE_MODEL).unwrap().too_large());
    let found = measure(&fx, id, "mock/small").unwrap();
    assert!(found.too_large() && found.omitted > 0, "{found:?}");
    assert_eq!(found.budget, 6_000);
}

#[test]
fn only_a_choice_for_this_switch_counts() {
    let fx = fixture();
    let id = chat(&fx, "native", 1, 100);
    // What earlier versions left on the session is never read.
    fx.state.db.set_migration_strategy(&id, Some(MigrationStrategy::Fresh)).unwrap();
    assert_eq!(pending_choice(&fx.state, id, "claude_code"), None);
    fx.state.db.set_preference(&choice_key(id), "claude_code:as_is").unwrap();
    assert_eq!(pending_choice(&fx.state, id, "codex"), None);
    assert_eq!(pending_choice(&fx.state, id, "claude_code"), Some(MigrationStrategy::AsIs));
    crate::engine_migration::record_last_engine(&fx.state, id, "native");
    assert!(pending_choice(&fx.state, id, "claude_code").is_some());
    crate::engine_migration::record_last_engine(&fx.state, id, "claude_code");
    assert_eq!(pending_choice(&fx.state, id, "claude_code"), None);
}

#[test]
fn decisions() {
    use MigrationStrategy::{AsIs, Fresh, Summarize};
    let assessment = |tokens, omitted| Assessment {
        from_key: "native".into(),
        to_key: "claude_code",
        tokens,
        budget: 100,
        messages: 4,
        carried: 4 - omitted,
        omitted,
    };
    let small = assessment(99, 0);
    let large = assessment(100, 2);
    let fits_window = assessment(100, 0);
    for choice in [None, Some(AsIs), Some(Summarize)] {
        assert_eq!(decide(&small, choice, true), Action::Carry);
    }
    assert_eq!(decide(&large, None, true), Action::Summarize);
    assert_eq!(decide(&large, None, false), Action::Carry);
    assert_eq!(decide(&large, Some(AsIs), true), Action::Carry);
    assert_eq!(decide(&large, Some(Summarize), false), Action::Carry);
    assert_eq!(decide(&fits_window, None, true), Action::Carry);
    assert_eq!(decide(&fits_window, Some(Summarize), true), Action::Summarize);
    assert_eq!(decide(&small, Some(Fresh), true), Action::Fresh);
}

#[tokio::test]
async fn an_unattended_large_switch_to_a_cli_engine_is_summarized() {
    let fx = fixture();
    let id = chat(&fx, "native", 10, 24_000);
    let mut messages = vec![("from telegram".to_string(), None)];
    let mut ack_tx = None;
    let incoming = Incoming { messages: &mut messages, model: Some(CLAUDE), ack_tx: &mut ack_tx, batch_id: None };
    let plan = prepare(&fx.state, &record(&fx, id), incoming).await.unwrap();
    assert!(plan.summarized_by.is_some(), "{plan:?}");
    assert_eq!(requests(&fx, Kind::Summary), 1);
    // The transcript stays; what goes to the engine is small now.
    assert!(texts(&fx, id).iter().any(|t| t.starts_with("q0 ")));
    assert!(!measure(&fx, id, CLAUDE).unwrap().too_large());
    assert_eq!(waiting(&fx, id), ["from telegram"]);
    assert!(messages[0].1.is_some());
}

/// What the last turn request held, as one string.
fn last_turn(fx: &Fixture) -> String {
    let requests = fx.model.requests.lock().unwrap();
    let (_, messages) = requests.iter().rev().find(|(k, _)| *k == Kind::Turn).expect("a turn");
    messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n")
}

#[tokio::test]
async fn as_is_to_a_small_api_model_leaves_out_the_oldest_turns_and_says_so() {
    let mut fx = fixture();
    small_window(&mut fx, 40_000);
    let id = chat(&fx, "claude_code", 0, 0);
    say(&fx, id, &format!("FIRST-FACT {}", "x".repeat(24_000)), "ok");
    for turn in 0..6 {
        say(&fx, id, &format!("q{turn} {}", "x".repeat(24_000)), "ok");
    }
    say(&fx, id, "SECOND-FACT", "ok");
    let preview = measure(&fx, id, "mock/small").unwrap();
    assert!(preview.too_large() && preview.omitted > 0, "{preview:?}");
    fx.state.db.set_preference(&choice_key(id), "native:as_is").unwrap();

    for text in ["what now", "and again"] {
        send_to(&fx, id, text, "mock/small").await.unwrap();
        let sent = last_turn(&fx);
        assert!(sent.contains("SECOND-FACT") && !sent.contains("FIRST-FACT"), "{text}");
        assert!(sent.contains("were left out when the model was switched"));
    }
    assert_eq!(requests(&fx, Kind::Summary), 0);
    assert_eq!(card(&fx, id), format!("Switched to mahcode · {} older messages left out", preview.omitted));
    assert!(texts(&fx, id).iter().any(|t| t.starts_with("FIRST-FACT")), "the chat keeps everything");
    let history = crate::dispatch::load_session_history(&fx.state.db, &id).unwrap();
    let count = history.len();
    assert_eq!(without_left_out(&fx.state, id, "mock/other", history).len(), count);
}

/// `agy` cuts a longer message from the end, so nothing may be that long.
#[tokio::test]
async fn antigravity_is_never_handed_more_than_it_reads() {
    let fx = fixture();
    // Under 50,000 tokens, yet over what `agy` reads.
    let id = chat(&fx, "claude_code", 8, 24_200);
    let model = "antigravity/gemini-helium-low";
    let to_agy = measure(&fx, id, model).unwrap();
    assert!(to_agy.tokens < SWITCH_ASK_TOKENS && to_agy.too_large(), "{to_agy:?}");
    assert!(to_agy.omitted > 0);

    let engine = ExternalEngineKind::Antigravity;
    let budget = external_budget(&fx.state, id, engine, Some(model), 9);
    let first = crate::engine_first_message::first_message_with_note(
        &fx.state, id, engine, "say hello", false, budget,
    );
    assert!(first.prompt.len() <= ANTIGRAVITY_MESSAGE_BYTES, "{}", first.prompt.len());
    assert!(first.prompt.ends_with("User: say hello") && first.omitted > 0);
}

#[tokio::test]
async fn messages_sent_during_the_summary_wait_and_run_in_order() {
    let fx = fixture();
    let (id, gate) = gated(&fx);
    let mut events = fx.state.event_bus.subscribe();
    let first = send(&fx, id, "first");
    until("summary requested", || requests(&fx, Kind::Summary) == 1).await;
    let migration = crate::migration_state::active_migration(&fx.state, &id).unwrap();
    assert_eq!(migration.headline, SUMMARIZING_HEADLINE);
    let second = send(&fx, id, "second");
    assert_eq!(waiting(&fx, id), ["first", "second"]);
    assert_eq!(requests(&fx, Kind::Turn), 0);

    gate.add_permits(4);
    first.await.unwrap();
    second.await.unwrap();

    let rows = texts(&fx, id);
    let at = |text: &str| rows.iter().position(|t| t == text).unwrap();
    assert!(at("first") < at("second"));
    assert_eq!((requests(&fx, Kind::Summary), requests(&fx, Kind::Turn)), (1, 2));
    assert!(waiting(&fx, id).is_empty());
    assert_eq!(card(&fx, id), "Switched to mahcode · earlier messages summarized");
    let finished = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|e| matches!(e, SystemEvent::SessionMigrationFinished { .. }))
        .count();
    assert_eq!(finished, 1);
}

#[tokio::test]
async fn a_failed_summary_carries_what_fits_and_says_so() {
    let mut fx = fixture();
    small_window(&mut fx, 40_000);
    let id = chat(&fx, "claude_code", 10, 24_000);
    fx.model.fail_summary.store(true, Ordering::SeqCst);
    let mut messages = vec![("go on".to_string(), None)];
    let mut ack_tx = None;
    let incoming = Incoming { messages: &mut messages, model: Some("mock/small"), ack_tx: &mut ack_tx, batch_id: None };
    let plan = prepare(&fx.state, &record(&fx, id), incoming).await.unwrap();
    assert!(plan.summary_failed && plan.summarized_by.is_none(), "{plan:?}");
}

#[tokio::test]
async fn a_message_removed_during_the_summary_is_not_sent() {
    let fx = fixture();
    let (id, gate) = gated(&fx);
    let turn = send(&fx, id, "take it back");
    until("summary requested", || requests(&fx, Kind::Summary) == 1).await;
    let held = crate::held_messages::waiting_list(&fx.state, id);
    crate::held_messages::remove(&fx.state, id, held[0].id);
    gate.add_permits(4);
    turn.await.unwrap();
    assert_eq!(requests(&fx, Kind::Turn), 0);
    assert!(!texts(&fx, id).contains(&"take it back".to_string()));
    assert_eq!(record(&fx, id).status, mahcode_core::SessionStatus::Idle);
}

#[tokio::test]
async fn stopping_the_summary_sends_nothing() {
    let fx = fixture();
    let (id, _gate) = gated(&fx);
    let turn = send(&fx, id, "never mind");
    until("summary requested", || requests(&fx, Kind::Summary) == 1).await;
    let pending = crate::session_stop::begin_user_stop(&fx.state, id).unwrap();
    crate::session_stop::finish_stop(&fx.state, pending).await;
    turn.await.unwrap();
    assert_eq!(requests(&fx, Kind::Turn), 0);
    assert!(texts(&fx, id).contains(&"never mind".to_string()), "kept in the chat");
    assert!(waiting(&fx, id).is_empty());
    assert_eq!(pending_choice(&fx.state, id, "native"), None, "asked again next time");
    assert!(crate::migration_state::active_migration(&fx.state, &id).is_none());
}

#[tokio::test]
async fn a_restart_during_the_summary_answers_once() {
    let fx = fixture();
    let (id, gate) = gated(&fx);
    let turn = send(&fx, id, "survive me");
    until("summary requested", || requests(&fx, Kind::Summary) == 1).await;
    // The daemon dies: the turn is dropped, the database stays.
    turn.abort();
    let _ = turn.await;
    assert_eq!(waiting(&fx, id), ["survive me"]);

    gate.add_permits(4);
    crate::held_messages::resume(&fx.state);
    until("answered", || requests(&fx, Kind::Turn) == 1 && waiting(&fx, id).is_empty()).await;
    assert_eq!(requests(&fx, Kind::Summary), 2);
    assert_eq!(texts(&fx, id).iter().filter(|t| *t == "survive me").count(), 1);
}
