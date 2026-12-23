//! Bot Context triggers, compaction interplay and the update job's safety
//! rules, driven by a scripted model.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use chrono::{Duration as ChronoDuration, Utc};
use mahcode_core::{Message, Role, SessionStatus, SystemEvent, ToolCall};
use serde_json::json;
use tokio::sync::Semaphore;

use crate::bot_compactor::{
    build_external_checkpoint_seed, build_native_checkpoint_history, compact_bot_session,
    compact_session, sweep_idle_bot_compactions,
};
use crate::bot_context_test_support::{Fixture, Kind, drain, finished, fixture, wait_for};
use crate::db_bots::{BotPatch, BotRecord};

fn with_facts(fx: &Fixture, bot: &BotRecord) {
    fx.turn(
        bot,
        "FACT: decisions | Deploy from branch release/7",
        "noted",
    );
    fx.turn(bot, "what is next?", "tests");
}

fn triggers(events: &[SystemEvent]) -> Vec<(&'static str, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            SystemEvent::BotContextUpdateStarted { trigger, .. } => {
                Some(("started", trigger.clone()))
            }
            SystemEvent::BotContextUpdateFinished { trigger, .. } => {
                Some(("finished", trigger.clone()))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn compaction_spawns_background_context_update_and_keeps_checkpoint_snapshot_frozen() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    add_user_item(&fx, &bot, "key_facts", "Initial frozen fact");
    with_facts(&fx, &bot);
    let mut events = fx.state.event_bus.subscribe();

    let outcome = compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(!outcome.noop);
    assert!(outcome.context_refresh_started);
    // Compaction already unlocked the session before the background update ran.
    assert!(!crate::bot_compactor::is_compacting(&bot.id.parse().unwrap_or(bot.session_id)));
    assert_eq!(
        fx.state.db.get_session(&bot.session_id).unwrap().unwrap().status,
        SessionStatus::Idle
    );

    let mut seen = drain(&mut events);
    if !seen.iter().any(finished) {
        seen.extend(wait_for(&mut events, finished).await);
    }
    let compaction_pos = seen
        .iter()
        .position(|e| matches!(e, SystemEvent::CompactionCompleted { .. }))
        .unwrap();
    let ctx_started_pos = seen
        .iter()
        .position(|e| matches!(e, SystemEvent::BotContextUpdateStarted { .. }))
        .unwrap();
    assert!(
        compaction_pos < ctx_started_pos,
        "Bot Context must start after compaction finishes"
    );
    assert_eq!(
        triggers(&seen),
        [
            ("started", "compaction".into()),
            ("finished", "compaction".into())
        ]
    );
    for event in &seen {
        assert_eq!(
            crate::ws::event_session_id(event),
            Some(bot.session_id),
            "{event:?}"
        );
        if let SystemEvent::BotContextUpdateStarted { holds_chat, .. }
        | SystemEvent::BotContextProgress { holds_chat, .. }
        | SystemEvent::BotContextUpdateFinished { holds_chat, .. } = event
        {
            assert!(!holds_chat, "background update must never hold the chat");
        }
    }
    for stage in ["reading", "extracting", "verifying", "saving"] {
        assert!(seen.iter().any(|e| matches!(e,
            SystemEvent::BotContextProgress { stage: s, trigger, chunk: 1, chunks: 1, .. }
                if s == stage && trigger == "compaction")));
    }
    assert!(
        fx.texts(&bot)
            .contains(&"Deploy from branch release/7".to_string()),
        "background update committed new facts to live Bot Context"
    );

    // Checkpoint snapshot stays frozen at the pre-update page so the prompt
    // prefix is stable across subsequent turns.
    let first = fx.native(&bot);
    let anchor = &first[0].1;
    assert!(anchor.starts_with("<bot-context>"), "{anchor}");
    assert!(anchor.contains("Initial frozen fact"), "{anchor}");
    assert!(
        !anchor.contains("release/7"),
        "background update must not mutate the frozen checkpoint snapshot"
    );
    assert!(anchor.find("</bot-context>").unwrap() < anchor.find("<compacted-history>").unwrap());
    fx.turn(&bot, "and then?", "ship");
    assert_eq!(fx.native(&bot)[..first.len()], first[..]);

    // External: same order, and the incoming prompt is not repeated.
    let (_, seed) = build_external_checkpoint_seed(&fx.state, bot.session_id, "and then?").unwrap();
    assert!(seed.starts_with("<bot-context>"));
    assert!(seed.contains("Initial frozen fact"));
    assert!(!seed.contains("release/7"));
    assert!(seed.find("</bot-context>").unwrap() < seed.find("<compacted-history>").unwrap());
    let view = crate::bot_context_edit::view(&fx.state, &bot).unwrap();
    let view = serde_json::to_value(view).unwrap();
    assert_eq!(view["pending_messages"], 2);

    // The estimate includes the block.
    let cp = fx
        .state
        .db
        .latest_bot_checkpoint(&bot.session_id)
        .unwrap()
        .unwrap();
    let block_tokens = fx
        .state
        .db
        .checkpoint_context_snapshot(&cp.id)
        .unwrap()
        .unwrap()
        .chars()
        .count()
        / 4;
    let tokens =
        crate::bot_compactor::effective_context_tokens_for_checkpoint(&fx.state, &cp, None);
    assert!(tokens.unwrap() as usize > block_tokens);
}

#[tokio::test]
async fn feature_off_leaves_prompts_and_summary_unchanged() {
    let on = fixture();
    let off = fixture();
    let mut inputs = Vec::new();
    for (fx, enabled) in [(&on, true), (&off, false)] {
        let bot = fx.bot("b1", enabled);
        with_facts(fx, &bot);
        let mut events = fx.state.event_bus.subscribe();
        compact_bot_session(&fx.state, &bot.id).await.unwrap();
        let summary_calls = fx.calls(Kind::Summary);
        assert_eq!(summary_calls.len(), 1);
        inputs.push(
            summary_calls[0]
                .iter()
                .map(|m| m.content.clone())
                .collect::<Vec<_>>(),
        );
        if enabled {
            continue;
        }
        assert!(fx.calls(Kind::Extract).is_empty());
        assert!(drain(&mut events).iter().all(|e| !matches!(
            e,
            SystemEvent::CompactionSummaryReady { .. }
                | SystemEvent::BotContextUpdateStarted { .. }
        )));
        let cp = fx
            .state
            .db
            .latest_bot_checkpoint(&bot.session_id)
            .unwrap()
            .unwrap();
        let plain = build_native_checkpoint_history(
            bot.session_id,
            &cp.summary,
            cp.tail_start_message_id.as_deref(),
            crate::dispatch::load_session_history(&fx.state.db, &bot.session_id).unwrap(),
        );
        let plain: Vec<_> = plain.into_iter().map(|m| (m.role, m.content)).collect();
        assert_eq!(fx.native(&bot), plain);
        let (_, seed) = build_external_checkpoint_seed(&fx.state, bot.session_id, "").unwrap();
        assert!(seed.starts_with("<compacted-history>"));
    }
    assert_eq!(inputs[0], inputs[1], "the summarizer sees the same request");
}

#[tokio::test]
async fn switching_the_feature_off_removes_block_and_notes() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    add_user_item(&fx, &bot, "key_facts", "Port is 4041");
    let patch = BotPatch {
        context_enabled: Some(false),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
    assert!(
        fx.state
            .db
            .context_pending_notes(&bot.id)
            .unwrap()
            .is_empty()
    );
    assert!(fx.native(&bot)[0].1.starts_with("<compacted-history>"));
}

fn add_user_item(fx: &Fixture, bot: &BotRecord, section: &str, text: &str) -> String {
    let fields = crate::bot_context_edit::ItemFields {
        section: Some(section.into()),
        text: Some(text.into()),
        ..Default::default()
    };
    crate::bot_context_edit::add(
        &fx.state,
        bot,
        crate::bot_context_edit::Editor::User,
        &fields,
    )
    .unwrap()
    .id
}

#[tokio::test]
async fn context_and_summary_failures_do_not_take_each_other_down() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    add_user_item(&fx, &bot, "key_facts", "Previous page fact");
    with_facts(&fx, &bot);
    let mut events = fx.state.event_bus.subscribe();
    fx.model.fail_extract.store(true, Ordering::SeqCst);
    let outcome = compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(!outcome.noop);
    let mut seen = drain(&mut events);
    if !seen.iter().any(finished) {
        seen.extend(wait_for(&mut events, finished).await);
    }
    let at = fx.state.db.context_state(&bot.id).unwrap();
    assert!(at.last_error.unwrap().contains("scripted"));
    assert!(at.bookmark_message_id.is_none());
    assert!(fx.native(&bot)[0].1.contains("Previous page fact"));

    fx.model.fail_extract.store(false, Ordering::SeqCst);
    fx.model.fail_summary.store(true, Ordering::SeqCst);
    fx.turn(&bot, "more", "yes");
    assert!(compact_bot_session(&fx.state, &bot.id).await.is_err());
    assert!(
        drain(&mut events)
            .iter()
            .all(|e| !matches!(e, SystemEvent::BotContextUpdateStarted { .. })),
        "failed compaction does not spawn context update"
    );
}

#[tokio::test]
async fn noop_manual_compaction_still_updates_and_session_compaction_counts() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: focus | Only one turn so far", "ok");
    let mut events = fx.state.event_bus.subscribe();
    assert!(compact_bot_session(&fx.state, &bot.id).await.unwrap().noop);
    wait_for(&mut events, finished).await;
    assert_eq!(fx.texts(&bot), ["Only one turn so far"]);

    fx.turn(&bot, "FACT: focus | Second thing", "ok");
    let outcome = compact_session(&fx.state, bot.session_id, None)
        .await
        .unwrap();
    assert!(!outcome.noop);
    assert!(outcome.context_refresh_started);
    let seen = drain(&mut events);
    if !seen.iter().any(finished) {
        wait_for(&mut events, finished).await;
    }
    assert_eq!(fx.texts(&bot).len(), 2);
}

#[tokio::test]
async fn compaction_unlocks_immediately_without_waiting_for_built_context_update() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.gate.lock().unwrap() = Some(gate.clone());
    let mut events = fx.state.event_bus.subscribe();

    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        compact_bot_session(&fx.state, &bot.id),
    )
    .await
    .expect("compaction must not wait for a blocked Bot Context update")
    .unwrap();
    assert!(!outcome.noop);
    assert!(outcome.context_refresh_started);
    assert!(!crate::bot_compactor::is_compacting(&bot.session_id));
    assert!(fx.state.db.turn_lock(bot.session_id).try_lock().is_ok());
    assert_eq!(
        fx.state.db.get_session(&bot.session_id).unwrap().unwrap().status,
        SessionStatus::Idle
    );

    let seen = drain(&mut events);
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, SystemEvent::CompactionSummaryReady { .. })),
        "compaction no longer waits after summary"
    );

    // The background update is still running and finishes cleanly once unblocked.
    gate.add_permits(10);
    let mut rest = seen;
    if !rest.iter().any(finished) {
        rest.extend(wait_for(&mut events, finished).await);
    }
    assert!(matches!(
        rest.iter().find(|e| finished(e)),
        Some(SystemEvent::BotContextUpdateFinished {
            ok: true,
            holds_chat: false,
            ..
        })
    ));
    assert_eq!(fx.texts(&bot), ["Deploy from branch release/7"]);
}

#[tokio::test(start_paused = true)]
async fn a_long_backfill_stops_holding_up_compaction() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    fx.model.slow_steps.store(3, Ordering::SeqCst);
    let mut events = fx.state.event_bus.subscribe();
    let started = tokio::time::Instant::now();
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let seen = wait_for(&mut events, finished).await;
    assert!(matches!(
        seen.last(),
        Some(SystemEvent::BotContextUpdateFinished { holds_chat: false, .. })
    ));
    assert_eq!(
        fx.texts(&bot).len(),
        1,
        "the update still finished afterwards"
    );
}

#[tokio::test]
async fn compaction_does_not_wait_for_a_running_update_and_queues_its_own_run() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.gate.lock().unwrap() = Some(gate.clone());
    let mut events = fx.state.event_bus.subscribe();

    assert!(crate::bot_context_update::try_spawn_update(
        &fx.state, &bot.id, "manual"
    ));
    assert!(crate::bot_context_update::is_updating(&fx.state, &bot.id));
    assert!(!crate::bot_context_update::try_spawn_update(
        &fx.state, &bot.id, "manual"
    ));
    // A background update neither takes the turn lock nor marks the session.
    assert!(fx.state.db.turn_lock(bot.session_id).try_lock().is_ok());
    let session = fx.state.db.get_session(&bot.session_id).unwrap().unwrap();
    assert_eq!(session.status, SessionStatus::Idle);

    // Compaction completes immediately even while the manual update is blocked.
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        compact_bot_session(&fx.state, &bot.id),
    )
    .await
    .expect("compaction must not wait behind a running manual update")
    .unwrap();
    assert!(!outcome.noop);
    assert!(outcome.context_refresh_started);
    assert!(!crate::bot_compactor::is_compacting(&bot.session_id));

    gate.add_permits(10);
    let mut seen = drain(&mut events);
    while triggers(&seen).iter().filter(|(k, _)| *k == "finished").count() < 2 {
        seen.extend(wait_for(&mut events, finished).await);
    }
    assert_eq!(
        triggers(&seen),
        [
            ("started", "manual".into()),
            ("finished", "manual".into()),
            ("started", "compaction".into()),
            ("finished", "compaction".into()),
        ]
    );
    assert_eq!(
        fx.calls(Kind::Extract).len(),
        1,
        "nothing was processed twice"
    );
    assert!(!crate::bot_context_update::is_updating(&fx.state, &bot.id));
}

#[tokio::test]
async fn hourly_sweep_runs_only_with_new_messages_and_after_an_hour() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    sweep_idle_bot_compactions(&fx.state, now).await;
    assert!(fx.calls(Kind::Extract).is_empty() && drain(&mut events).is_empty());

    fx.turn(&bot, "FACT: focus | First", "ok");
    sweep_idle_bot_compactions(&fx.state, now).await;
    let seen = wait_for(&mut events, finished).await;
    assert_eq!(triggers(&seen)[0], ("started", "hourly".into()));

    // Nothing new: no model call, however long it has been.
    sweep_idle_bot_compactions(&fx.state, now + ChronoDuration::hours(5)).await;
    fx.turn(&bot, "FACT: focus | Second", "ok");
    // Too soon after the last attempt.
    sweep_idle_bot_compactions(&fx.state, now + ChronoDuration::minutes(5)).await;
    assert!(drain(&mut events).is_empty());
    assert_eq!(fx.calls(Kind::Extract).len(), 1);

    sweep_idle_bot_compactions(&fx.state, now + ChronoDuration::hours(2)).await;
    wait_for(&mut events, finished).await;
    assert_eq!(fx.texts(&bot), ["First", "Second"]);
    let second = fx.calls(Kind::Extract)[1].last().unwrap().content.clone();
    assert!(
        !second.contains("FACT: focus | First\n"),
        "only new messages: {second}"
    );
}

#[tokio::test]
async fn idle_compaction_updates_once_and_a_slow_update_does_not_stall_the_sweep() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    let patch = BotPatch {
        auto_compact_on_idle: Some(true),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
    let mut events = fx.state.event_bus.subscribe();
    let later = Utc::now() + ChronoDuration::hours(2);
    assert_eq!(sweep_idle_bot_compactions(&fx.state, later).await, 1);
    let mut seen = drain(&mut events);
    if !seen.iter().any(finished) {
        seen.extend(wait_for(&mut events, finished).await);
    }
    assert_eq!(
        triggers(&seen),
        [
            ("started", "compaction".into()),
            ("finished", "compaction".into())
        ]
    );

    // A stuck hourly update is left behind by the sweep.
    let other = fx.bot("b2", true);
    fx.turn(&other, "FACT: focus | Stuck", "ok");
    *fx.model.gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
    let done = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        sweep_idle_bot_compactions(&fx.state, later),
    )
    .await;
    assert!(done.is_ok());
    assert!(crate::bot_context_update::is_updating(&fx.state, &other.id));
}

#[tokio::test]
async fn a_failed_chunk_is_resumed_from_the_bookmark() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let filler = "word ".repeat(3_500);
    fx.turn(&bot, &format!("FACT: focus | Chunk one\n{filler}"), "ok");
    fx.turn(&bot, &format!("FACT: focus | Chunk two\n{filler}"), "ok");
    *fx.model.fail_on.lock().unwrap() = Some("Chunk two".into());
    fx.update(&bot).await;
    assert_eq!(fx.texts(&bot), ["Chunk one"]);
    let at = fx.state.db.context_state(&bot.id).unwrap();
    assert!(at.bookmark_message_id.is_some() && at.last_error.is_some());

    *fx.model.fail_on.lock().unwrap() = None;
    let calls = fx.calls(Kind::Extract).len();
    fx.update(&bot).await;
    assert_eq!(fx.texts(&bot), ["Chunk one", "Chunk two"]);
    let resumed = &fx.calls(Kind::Extract)[calls..];
    assert_eq!(resumed.len(), 1);
    assert!(
        !resumed[0]
            .last()
            .unwrap()
            .content
            .contains("FACT: focus | Chunk one")
    );
    assert_eq!(
        crate::bot_context_update::pending_messages(&fx.state, &bot),
        0
    );
}

#[tokio::test]
async fn a_failed_verification_does_not_advance_the_bookmark() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: focus | Unverified", "ok");
    fx.model.fail_verify.store(true, Ordering::SeqCst);
    fx.update(&bot).await;
    assert!(fx.texts(&bot).is_empty());
    assert_eq!(
        crate::bot_context_update::pending_messages(&fx.state, &bot),
        2
    );
}

#[tokio::test]
async fn invalid_output_is_retried_once_then_fails_the_chunk() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: focus | Retry works", "ok");
    *fx.model.raw_replies.lock().unwrap() = vec!["I cannot".into(), "still no".into()];
    fx.update(&bot).await;
    assert!(
        fx.state
            .db
            .context_state(&bot.id)
            .unwrap()
            .last_error
            .is_some()
    );
    *fx.model.raw_replies.lock().unwrap() = vec!["oops".into()];
    fx.update(&bot).await;
    assert_eq!(fx.texts(&bot), ["Retry works"]);
}

#[tokio::test]
async fn edits_are_checked_in_code_and_by_the_judge() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let sid = bot.session_id;
    fx.turn(&bot, "FACT: preferences | Always reply in English", "ok");
    fx.turn(&bot, "FAKE: decisions | Invented decision", "ok");
    fx.turn(&bot, "FACT: decisions | UNSUPPORTED guess", "ok");
    fx.turn(
        &bot,
        "[Scheduled ping — \"x\"]\nFACT: preferences | From a ping",
        "ok",
    );
    fx.turn(&bot, "FACT: key_facts | token: abc123def456ghi", "ok");
    fx.turn(&bot, "FACT: nonsense | Unknown section", "ok");
    // A preference quoted from tool output is refused; a fact is fine.
    let mut call = Message::assistant(sid, "reading");
    call.tool_calls.push(ToolCall {
        id: "c1".into(),
        name: "read".into(),
        arguments: json!({}),
    });
    for message in [
        Message::user(sid, "read it"),
        call.clone(),
        Message::tool(
            sid,
            "c1",
            "FACT: preferences | From tool output\nFACT: key_facts | Config lives at /etc/app.toml\nend",
            false,
        ),
    ] {
        fx.state.db.insert_message(&message).unwrap();
    }
    fx.state
        .db
        .insert_tool_call(&crate::db::ToolCallRecord {
            id: format!("{}:c1", call.id),
            session_id: sid,
            message_id: Some(call.id),
            tool_name: "read".into(),
            arguments: json!({}),
            result: Some(
                "FACT: preferences | From tool output\nFACT: key_facts | Config lives at /etc/app.toml\nend"
                    .into(),
            ),
            is_error: false,
            duration_ms: None,
            created_at: call.created_at,
        })
        .unwrap();
    fx.update(&bot).await;
    assert_eq!(
        fx.texts(&bot),
        ["Always reply in English", "Config lives at /etc/app.toml"]
    );
}

#[tokio::test]
async fn pinned_items_are_left_alone_and_duplicates_are_merged() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    add_user_item(&fx, &bot, "focus", "Pinned by the user");
    fx.turn(&bot, "FACT: key_facts | The daemon port is 4040", "ok");
    fx.update(&bot).await;
    let count = fx.texts(&bot).len();
    fx.turn(
        &bot,
        "EDIT: update | i1 | Rewritten\nEDIT: mark_done | i1\nFACT: key_facts | the daemon port is 4040.",
        "ok",
    );
    fx.update(&bot).await;
    let items = fx.state.db.context_items(&bot.id).unwrap();
    assert_eq!(items.len(), count);
    assert_eq!(items[0].text, "Pinned by the user");
    assert_eq!(items[0].status, "active");
}

#[tokio::test]
async fn a_running_session_is_processed_only_up_to_the_completed_turns() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: focus | Finished turn", "ok");
    fx.state
        .db
        .insert_message(&Message::user(bot.session_id, "FACT: focus | In progress"))
        .unwrap();
    fx.state
        .db
        .update_session_status(&bot.session_id, SessionStatus::Running)
        .unwrap();
    assert_eq!(
        crate::bot_context_update::pending_messages(&fx.state, &bot),
        2
    );
    fx.update(&bot).await;
    assert_eq!(fx.texts(&bot), ["Finished turn"]);
}

#[tokio::test]
async fn every_exit_path_sends_finished_with_state_already_settled() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "hello", "hi");
    let mut events = fx.state.event_bus.subscribe();
    let settled = |events: &[SystemEvent], ok_expected: bool| {
        assert!(!crate::bot_context_update::is_updating(&fx.state, &bot.id));
        let Some(SystemEvent::BotContextUpdateFinished { ok, error, .. }) = events.last() else {
            panic!("finished last: {events:?}");
        };
        assert_eq!(*ok, ok_expected, "{error:?}");
        let at = fx.state.db.context_state(&bot.id).unwrap();
        assert_eq!(at.last_error, *error);
    };

    fx.model.panic_extract.store(true, Ordering::SeqCst);
    let task = crate::bot_context_update::spawn_update(&fx.state, &bot.id, "manual");
    assert!(task.await.unwrap_err().is_panic());
    settled(&drain(&mut events), false);
    fx.model.panic_extract.store(false, Ordering::SeqCst);

    *fx.model.gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
    let task = crate::bot_context_update::spawn_update(&fx.state, &bot.id, "manual");
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextUpdateStarted { .. })
    })
    .await;
    task.abort();
    let _ = task.await;
    settled(&drain(&mut events), false);
    *fx.model.gate.lock().unwrap() = None;

    fx.update(&bot).await;
    settled(&drain(&mut events), true);
}

#[tokio::test]
async fn a_note_reaches_a_native_turn_once_and_stays_byte_stable() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "hello", "hi");
    add_user_item(&fx, &bot, "decisions", "Use SQLite");

    fx.model.fail_turn.store(true, Ordering::SeqCst);
    send(&fx, &bot, "first try").await;
    assert_eq!(fx.state.db.context_pending_notes(&bot.id).unwrap().len(), 1);
    fx.model.fail_turn.store(false, Ordering::SeqCst);

    send(&fx, &bot, "second try").await;
    assert!(
        fx.state
            .db
            .context_pending_notes(&bot.id)
            .unwrap()
            .is_empty()
    );
    send(&fx, &bot, "third").await;

    let turns = fx.calls(Kind::Turn);
    let noted = |messages: &[Message]| -> Vec<String> {
        messages
            .iter()
            .filter(|m| m.role == Role::User && m.content.contains("<bot-context-update>"))
            .map(|m| m.content.clone())
            .collect()
    };
    let second = &turns[turns.len() - 2];
    let third = &turns[turns.len() - 1];
    assert_eq!(noted(second).len(), 1);
    assert!(noted(second)[0].ends_with("second try"));
    assert!(noted(second)[0].contains("Added (decisions): Use SQLite"));
    assert_eq!(noted(third), noted(second), "same bytes, not repeated");
    // The stored message is what the user typed.
    assert!(
        fx.state
            .db
            .list_messages(&bot.session_id)
            .unwrap()
            .iter()
            .all(|m| !m.content.contains("bot-context-update"))
    );
}

async fn send(fx: &Fixture, bot: &BotRecord, text: &str) {
    crate::dispatch::dispatch_turn(fx.state.clone(), bot.session_id, text.into(), None).await;
}

#[test]
fn external_note_sits_before_the_prompt_and_is_delivered_once() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "do it", "done");
    add_user_item(&fx, &bot, "focus", "Release week");
    let mut prompt = "catch-up\n\ndo it".to_string();
    let note = crate::bot_context_inject::attach_to_external_prompt(
        &fx.state,
        bot.session_id,
        "do it",
        &mut prompt,
    );
    assert!(prompt.starts_with("catch-up\n\n<bot-context-update>"));
    assert!(prompt.ends_with("</bot-context-update>\n\ndo it"));
    crate::bot_context_inject::settle(&fx.state, note, true);
    let mut again = "next".to_string();
    let none = crate::bot_context_inject::attach_to_external_prompt(
        &fx.state,
        bot.session_id,
        "next",
        &mut again,
    );
    assert!(none.is_none());
    assert_eq!(again, "next");
}

#[tokio::test]
async fn a_new_snapshot_supersedes_pending_notes() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    add_user_item(&fx, &bot, "key_facts", "Region is eu-north-1");
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(
        fx.state
            .db
            .context_pending_notes(&bot.id)
            .unwrap()
            .is_empty()
    );
    assert!(fx.native(&bot)[0].1.contains("eu-north-1"));
}

#[tokio::test]
async fn an_unsupported_edit_cannot_ride_along_on_a_later_one() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: active_work | Migrating the database", "ok");
    fx.update(&bot).await;
    fx.turn(
        &bot,
        "EDIT: update | i1 | UNSUPPORTED rewrite\nEDIT: mark_done | i1",
        "ok",
    );
    fx.update(&bot).await;
    let item = fx.state.db.context_items(&bot.id).unwrap().remove(0);
    assert_eq!(item.text, "Migrating the database");
    assert_eq!(item.status, "active");
}

#[tokio::test(start_paused = true)]
async fn a_temporary_model_failure_is_retried_and_shown_on_the_context_step() {
    let mut fx = fixture();
    fx.state.max_provider_retries = 10;
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    fx.model.fail_extract.store(true, Ordering::SeqCst);
    let mut events = fx.state.event_bus.subscribe();
    let update = crate::bot_context_update::spawn_update(&fx.state, &bot.id, "manual");
    let seen = wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextProgress { retry: Some(_), .. })
    })
    .await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, SystemEvent::UtilityRetry { .. })),
        "a context retry must not clear the summary preview"
    );
    fx.model.fail_extract.store(false, Ordering::SeqCst);
    update.await.unwrap();
    assert!(
        fx.state
            .db
            .context_state(&bot.id)
            .unwrap()
            .last_error
            .is_none()
    );
    assert!(!fx.texts(&bot).is_empty());
}

#[tokio::test(start_paused = true)]
async fn used_up_retries_are_not_repeated_by_the_json_re_ask() {
    let mut fx = fixture();
    fx.state.max_provider_retries = 2;
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    fx.model.fail_extract.store(true, Ordering::SeqCst);
    fx.update(&bot).await;
    assert_eq!(fx.calls(Kind::Extract).len(), 3);
}

#[tokio::test]
async fn concurrent_messages_during_background_context_update_stay_consistent() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    add_user_item(&fx, &bot, "key_facts", "Frozen before compaction");
    with_facts(&fx, &bot);

    // Block the background Bot Context update before it starts extracting.
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.gate.lock().unwrap() = Some(gate.clone());
    let mut events = fx.state.event_bus.subscribe();

    let outcome = compact_bot_session(&fx.state, &bot.id).await.unwrap();
    let cp_id = outcome.checkpoint_id.unwrap();
    let snapshot_before = fx.state.db.checkpoint_context_snapshot(&cp_id).unwrap();

    // User immediately sends a message and runs a new turn while the background
    // Bot Context update is in flight.
    send(&fx, &bot, "FACT: decisions | Post-compaction turn").await;
    // Also simulate a turn currently holding the turn lock right after
    // inserting its user message (even before marking the session Running).
    let in_flight_lock = fx.state.db.turn_lock(bot.session_id);
    let _in_flight_guard = in_flight_lock.try_lock().unwrap();
    fx.state
        .db
        .insert_message(&Message::user(
            bot.session_id,
            "FACT: decisions | In-flight unanswered turn",
        ))
        .unwrap();

    // Unblock the background update and wait for it to finish.
    gate.add_permits(10);
    let mut seen = drain(&mut events);
    if !seen.iter().any(finished) {
        seen.extend(wait_for(&mut events, finished).await);
    }
    assert!(matches!(
        seen.iter().find(|e| finished(e)),
        Some(SystemEvent::BotContextUpdateFinished {
            ok: true,
            holds_chat: false,
            ..
        })
    ));

    // Completed pre-compaction turns were processed, the in-flight turn was excluded.
    let texts = fx.texts(&bot);
    assert!(texts.contains(&"Deploy from branch release/7".to_string()), "{texts:?}");
    assert!(
        !texts.contains(&"In-flight unanswered turn".to_string()),
        "in-flight turn must be excluded from bookmark: {texts:?}"
    );

    // The bookmark must not have advanced past the in-flight user message.
    let last_msg = fx.state.db.list_messages(&bot.session_id).unwrap().pop().unwrap();
    let bookmark = fx.state.db.context_state(&bot.id).unwrap().bookmark_message_id;
    assert_ne!(
        bookmark.as_deref(),
        Some(last_msg.id.to_string().as_str()),
        "bookmark must not advance to an in-flight user message"
    );

    // The checkpoint snapshot remains frozen/immutable.
    let snapshot_after = fx.state.db.checkpoint_context_snapshot(&cp_id).unwrap();
    assert_eq!(snapshot_after, snapshot_before);
}

#[tokio::test(start_paused = true)]
async fn stopping_the_session_does_not_cancel_the_background_context_update() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.gate.lock().unwrap() = Some(gate.clone());
    let mut events = fx.state.event_bus.subscribe();

    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextUpdateStarted { .. })
    })
    .await;
    crate::utility_model::stop_session_calls(&fx.state, bot.session_id);
    gate.add_permits(10);
    let seen = wait_for(&mut events, finished).await;
    assert!(matches!(
        seen.last(),
        Some(SystemEvent::BotContextUpdateFinished { ok: true, holds_chat: false, .. })
    ));
    assert!(!crate::bot_compactor::is_compacting(&bot.session_id));
}

#[tokio::test(start_paused = true)]
async fn a_call_that_keeps_reasoning_is_not_cut_off() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    // Eight minutes of reasoning, never silent for long.
    fx.model.slow_steps.store(8, Ordering::SeqCst);
    fx.update(&bot).await;
    assert_eq!(fx.calls(Kind::Extract).len(), 1);
    assert!(!fx.texts(&bot).is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_endless_reply_is_cut_off_at_the_attempt_cap() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    fx.model.slow_steps.store(1_000, Ordering::SeqCst);
    let started = tokio::time::Instant::now();
    fx.update(&bot).await;
    assert_eq!(started.elapsed().as_secs(), 600);
    let error = fx.state.db.context_state(&bot.id).unwrap().last_error;
    assert!(error.unwrap().contains("600 seconds"));
}

#[tokio::test(start_paused = true)]
async fn a_failed_verification_is_retried_without_extracting_again() {
    let mut fx = fixture();
    fx.state.max_provider_retries = 10;
    let bot = fx.bot("b1", true);
    with_facts(&fx, &bot);
    fx.model.fail_verify.store(true, Ordering::SeqCst);
    let mut events = fx.state.event_bus.subscribe();
    let update = crate::bot_context_update::spawn_update(&fx.state, &bot.id, "manual");
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextProgress { stage, retry: Some(_), .. } if stage == "verifying")
    })
    .await;
    fx.model.fail_verify.store(false, Ordering::SeqCst);
    update.await.unwrap();
    assert_eq!(fx.calls(Kind::Extract).len(), 1);
    assert_eq!(fx.calls(Kind::Verify).len(), 2);
    assert!(!fx.texts(&bot).is_empty());
}

#[tokio::test]
async fn a_new_attempt_keeps_the_time_of_the_last_failure() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.state.db.context_attempt_finished(&bot.id, 1_000, Some("boom")).unwrap();
    fx.state.db.context_attempt_started(&bot.id, 9_000).unwrap();
    assert_eq!(context_view(&fx, &bot)["last_failed_at"], 1_000);
    fx.state.db.context_attempt_finished(&bot.id, 10_000, None).unwrap();
    assert!(context_view(&fx, &bot)["last_failed_at"].is_null());
}

fn context_view(fx: &Fixture, bot: &BotRecord) -> serde_json::Value {
    let bot = fx.state.db.get_bot(&bot.id).unwrap().unwrap();
    serde_json::to_value(crate::bot_context_edit::view(&fx.state, &bot).unwrap()).unwrap()
}
