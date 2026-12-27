//! With no model chosen, background jobs make no provider call; they run once
//! one is chosen. The fixture's provider records every request.

use chrono::{Duration, Utc};

use crate::ServerError;
use crate::bot_context_test_support::{Fixture, fixture};
use crate::db_bots::BotRecord;
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::routes::ConfiguredModel;

const FREE: &str = "kilo/nvidia/some-model:free";

/// A server whose default model is mahcode's own fallback.
fn builtin() -> Fixture {
    let fx = fixture();
    fx.state.db.mark_default_model_builtin();
    fx
}

fn choose(fx: &Fixture) {
    fx.state
        .db
        .set_preference(HANDOFF_MODEL_PREF_KEY, "mock/model")
        .unwrap();
}

fn calls(fx: &Fixture) -> usize {
    fx.model.requests.lock().unwrap().len()
}

fn chatting_bot(fx: &Fixture, context: bool) -> BotRecord {
    let bot = fx.bot("b1", context);
    fx.turn(&bot, "FACT: focus | Ship the release", "On it.");
    fx.turn(&bot, "And the notes?", "Next.");
    bot
}

fn runs_free(fx: &mut Fixture, bot: &BotRecord) {
    fx.state.models.insert(
        FREE.into(),
        ConfiguredModel {
            name: None,
            context_window_tokens: None,
            vision: None,
        },
    );
    fx.state
        .db
        .update_session_selected_model(&bot.session_id, Some(FREE))
        .unwrap();
}

#[tokio::test]
async fn shortening_waits_for_a_model_and_loses_nothing() {
    let fx = builtin();
    let bot = chatting_bot(&fx, false);
    let before = fx.native(&bot);
    let result = crate::bot_compactor::compact_session(&fx.state, bot.session_id, None).await;
    assert!(matches!(result, Err(ServerError::UtilityModelNeeded(_))));
    assert_eq!(calls(&fx), 0);
    assert_eq!(fx.native(&bot), before);

    choose(&fx);
    let done = crate::bot_compactor::compact_session(&fx.state, bot.session_id, None)
        .await
        .unwrap();
    assert!(!done.noop && calls(&fx) > 0);
}

#[tokio::test]
async fn idle_shortening_is_skipped_quietly_then_runs() {
    let fx = builtin();
    let bot = chatting_bot(&fx, false);
    fx.state
        .db
        .update_bot(
            &bot.id,
            &crate::db_bots::BotPatch {
                auto_compact_on_idle: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    let later = Utc::now() + Duration::hours(3);
    let done = crate::bot_compactor::sweep_idle_bot_compactions(&fx.state, later).await;
    assert_eq!((done, calls(&fx)), (0, 0));

    choose(&fx);
    let done = crate::bot_compactor::sweep_idle_bot_compactions(&fx.state, later).await;
    assert_eq!(done, 1);
}

#[tokio::test]
async fn bot_notes_wait_unread_then_are_written() {
    let fx = builtin();
    let bot = chatting_bot(&fx, true);
    let later = Utc::now() + Duration::hours(3);
    let trigger = |fx: &Fixture| crate::bot_context_trigger::sweep_trigger(&fx.state, &bot, later, true);
    assert_eq!(trigger(&fx), None);
    crate::bot_context_trigger::update_before_compaction(fx.state.clone(), bot.id.clone()).await;
    assert!(crate::utility_choice::missing_for(&fx.state, &bot));
    assert_eq!(calls(&fx), 0);
    assert!(crate::bot_context_update::pending_messages(&fx.state, &bot) > 0);
    assert_eq!(fx.state.db.context_state(&bot.id).unwrap().last_error, None);

    choose(&fx);
    assert_eq!(trigger(&fx), Some("idle"));
    fx.update(&bot).await;
    assert_eq!(fx.texts(&bot), ["Ship the release"]);
}

#[tokio::test]
async fn jobs_you_start_ask_for_a_model_first() {
    let fx = builtin();
    let bot = chatting_bot(&fx, false);
    let ids = [bot.session_id];
    let handoff =
        crate::dispatch_handoff::handoff_session(&fx.state, bot.session_id, None, false, false);
    assert!(matches!(handoff.await, Err(ServerError::UtilityModelNeeded(_))));
    assert_eq!(crate::engine_switch::summary_model(&fx.state, bot.session_id), None);
    assert_eq!(crate::combine_runner::resolve_combine_model(&fx.state, &ids), None);
    assert_eq!(crate::engine_bridge_summary::resolve_bridge_model(&fx.state, None), None);
    assert_eq!(calls(&fx), 0);

    choose(&fx);
    let chosen = Some("mock/model".to_string());
    assert_eq!(crate::engine_switch::summary_model(&fx.state, bot.session_id), chosen);
    assert_eq!(crate::combine_runner::resolve_combine_model(&fx.state, &ids), chosen);
    assert_eq!(crate::engine_bridge_summary::resolve_bridge_model(&fx.state, None), chosen);
    crate::dispatch_handoff::handoff_session(&fx.state, bot.session_id, None, false, false)
        .await
        .unwrap();
    assert!(calls(&fx) > 0);
}

#[test]
fn a_cli_chat_keeps_its_provisional_title() {
    let fx = builtin();
    let title = || crate::session_titler::title_model(&fx.state, &[], Some("claude-code/sonnet"));
    assert_eq!(title(), None);
    choose(&fx);
    assert_eq!(title().as_deref(), Some("mock/model"));
}

#[tokio::test]
async fn reflection_needs_its_own_model() {
    let fx = builtin();
    chatting_bot(&fx, false);
    let run = crate::reflection::run_reflection(&fx.state, crate::db_memories_types::ReflectionTrigger::Manual);
    assert!(run.await.is_err());
    assert_eq!(calls(&fx), 0);
}

#[tokio::test]
async fn a_default_the_user_chose_still_works() {
    let fx = fixture();
    let bot = chatting_bot(&fx, false);
    crate::bot_compactor::compact_session(&fx.state, bot.session_id, None)
        .await
        .unwrap();
    assert!(calls(&fx) > 0);
}

#[tokio::test]
async fn a_chat_on_a_free_model_may_use_it_for_its_own_jobs() {
    let mut fx = builtin();
    let bot = chatting_bot(&fx, false);
    runs_free(&mut fx, &bot);
    assert_eq!(
        crate::engine_switch::summary_model(&fx.state, bot.session_id).as_deref(),
        Some(FREE)
    );
    crate::bot_compactor::compact_session(&fx.state, bot.session_id, None)
        .await
        .unwrap();
    assert!(calls(&fx) > 0);
    // Not for a job that reads another chat as well.
    let other = fx.bot("b2", false);
    let both = [bot.session_id, other.session_id];
    assert_eq!(crate::combine_runner::resolve_combine_model(&fx.state, &both), None);
}

#[test]
fn every_free_kilo_name_counts_as_recording() {
    for id in [
        "kilo/kilo-auto/free",
        "kilo/kilo-auto/free#high",
        "kilo/openrouter/free",
        "kilo/upstage/solar-mini-4-5-free",
        "kilo/reflection/beam-contributor",
        "kilo/nvidia/nemotron-3.5-super-vl:free",
    ] {
        assert!(super::records_text(id), "{id}");
    }
    assert!(!super::records_text("kilo/kilo-auto/balanced"));
    assert!(!super::records_text("wirellm/main"));
    // The model onboarding suggests first is one of them.
    let suggested = crate::onboarding::free_models(|_| true);
    assert!(suggested.iter().all(|id| super::records_text(id)));
}
