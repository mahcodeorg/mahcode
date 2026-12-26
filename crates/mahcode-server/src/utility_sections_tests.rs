//! Which model each background job asks, by kind of chat, with the General and
//! Private utility models set, one of them, or neither.

use chrono::{Duration, Utc};
use mahcode_core::{Session, SessionId};

use crate::bot_context_test_support::{Fixture, PROJECT, fixture};
use crate::db_bots::{BotPatch, BotRecord};
use crate::db_utility::Section;
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::routes::ConfiguredModel;
use crate::utility_choice::PRIVATE_MODEL_PREF_KEY;

const GENERAL: &str = "mock/general";
const PRIVATE: &str = "mock/private";
const OWN: &str = "mock/own";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Chat {
    General,
    Private,
    OwnModel,
    Alone,
}

const CHATS: [Chat; 4] = [
    Chat::General,
    Chat::Private,
    Chat::OwnModel,
    Chat::Alone,
];

#[derive(Clone, Copy, Debug)]
struct Set {
    general: bool,
    private: bool,
}

const SETS: [Set; 4] = [
    Set { general: true, private: true },
    Set { general: true, private: false },
    Set { general: false, private: true },
    Set { general: false, private: false },
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Job {
    Shorten,
    Watchdog,
    Notes,
    Handoff,
    EngineSwitch,
    Combine,
    Bridge,
    Draft,
    Title,
}

struct Case {
    fx: Fixture,
    session: SessionId,
    bot: Option<BotRecord>,
}

fn case(chat: Chat, set: Set) -> Case {
    let mut fx = fixture();
    fx.state.db.mark_default_model_builtin();
    for id in [GENERAL, PRIVATE, OWN] {
        fx.state.models.insert(
            id.into(),
            ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        );
    }
    if set.general {
        fx.state.db.set_preference(HANDOFF_MODEL_PREF_KEY, GENERAL).unwrap();
    }
    if set.private {
        fx.state.db.set_preference(PRIVATE_MODEL_PREF_KEY, PRIVATE).unwrap();
    }
    let bot = (chat != Chat::Alone).then(|| fx.bot("b1", true));
    let session = match &bot {
        Some(bot) => bot.session_id,
        None => {
            let mut chat = Session::new("Code", PROJECT, None);
            chat.status = mahcode_core::SessionStatus::Idle;
            fx.state.db.insert_session(&chat).unwrap()
        }
    };
    match (&bot, chat) {
        (Some(bot), Chat::Private) => {
            fx.state.db.set_bot_section(&bot.id, Section::Private).unwrap();
        }
        (Some(bot), Chat::OwnModel) => {
            let patch = BotPatch {
                compactor_model: Some(Some(OWN.into())),
                ..Default::default()
            };
            fx.state.db.update_bot(&bot.id, &patch).unwrap();
        }
        _ => {}
    }
    let bot = bot.map(|b| fx.state.db.get_bot(&b.id).unwrap().unwrap());
    for turn in 0..8 {
        for message in [
            mahcode_core::Message::user(session, format!("FACT: focus | Ship release {turn}")),
            mahcode_core::Message::assistant(session, "On it."),
        ] {
            fx.state.db.insert_message(&message).unwrap();
        }
    }
    Case { fx, session, bot }
}

/// The model the job uses; `None` when it waits. Jobs that run here are
/// checked against what the fake provider was actually asked.
async fn model_used(case: &Case, job: Job) -> Option<String> {
    let state = &case.fx.state;
    let session = case.session;
    let asked = || {
        let asked = case.fx.model.asked.lock().unwrap();
        assert!(asked.windows(2).all(|w| w[0] == w[1]), "{asked:?}");
        asked.first().cloned()
    };
    match job {
        Job::Shorten => {
            let _ = crate::bot_compactor::compact_session(state, session, None).await;
            asked()
        }
        Job::Watchdog => {
            let bot = case.bot.as_ref().and_then(|b| b.compactor_model.as_deref());
            crate::bot_compactor::resolve_compactor_model(state, bot, None, Some(session)).ok()
        }
        Job::Notes => {
            let bot = case.bot.as_ref()?;
            if let Some(update) =
                crate::bot_context_update::try_spawn_update(state, &bot.id, "manual")
            {
                let _ = update.await;
            }
            asked()
        }
        Job::Handoff => {
            let done = crate::dispatch_handoff::handoff_session(state, session, None, false, false);
            let _ = done.await;
            asked()
        }
        Job::EngineSwitch => crate::engine_switch::summary_model(state, session),
        Job::Combine => crate::combine_runner::resolve_combine_model(state, &[session]),
        Job::Bridge => {
            let record = state.db.get_session(&session).unwrap();
            crate::engine_bridge_summary::resolve_bridge_model(state, record.as_ref())
        }
        Job::Draft => {
            let record = state.db.get_session(&session).unwrap().unwrap();
            let workspace = record.workspace_id.expect("a session has a workspace");
            crate::engine_bridge_summary::resolve_draft_model(state, &workspace).ok()
        }
        Job::Title => {
            crate::session_titler::title_model(state, &[session], Some("claude-code/sonnet"))
        }
    }
}

fn expected(chat: Chat, set: Set, job: Job) -> Option<&'static str> {
    // A bot's own model does its shortening, notes and engine switches.
    let own = chat == Chat::OwnModel
        && matches!(
            job,
            Job::Shorten | Job::Watchdog | Job::Notes | Job::EngineSwitch
        );
    if own {
        return Some(OWN);
    }
    if chat == Chat::Private {
        set.private.then_some(PRIVATE)
    } else {
        set.general.then_some(GENERAL)
    }
}

#[tokio::test]
async fn every_job_asks_the_model_of_its_chat_and_never_the_other() {
    let jobs = [
        Job::Shorten,
        Job::Watchdog,
        Job::Notes,
        Job::Handoff,
        Job::EngineSwitch,
        Job::Combine,
        Job::Bridge,
        Job::Draft,
        Job::Title,
    ];
    let mut wrong = Vec::new();
    for chat in CHATS {
        for set in SETS {
            for job in jobs {
                if job == Job::Notes && chat == Chat::Alone {
                    continue;
                }
                let used = model_used(&case(chat, set), job).await;
                // Providers may be handed the id without its prefix.
                let short = used.as_deref().map(|m| m.rsplit('/').next().unwrap());
                let want = expected(chat, set, job).map(|m| m.rsplit('/').next().unwrap());
                if short != want {
                    wrong.push(format!("{chat:?} {set:?} {job:?}: {used:?}, want {want:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn a_changed_choice_applies_to_the_next_job() {
    let both = Set { general: true, private: true };
    let case = case(Chat::General, both);
    let bot = case.bot.clone().unwrap();
    let model = || model_used(&case, Job::EngineSwitch);
    assert_eq!(model().await.as_deref(), Some(GENERAL));
    case.fx.state.db.set_bot_section(&bot.id, Section::Private).unwrap();
    assert_eq!(model().await.as_deref(), Some(PRIVATE));
    case.fx.state.db.set_bot_section(&bot.id, Section::General).unwrap();
    assert_eq!(model().await.as_deref(), Some(GENERAL));
}

#[tokio::test]
async fn workers_and_combined_chats_of_a_private_bot_stay_private() {
    let case = case(Chat::Private, Set { general: true, private: true });
    let state = &case.fx.state;
    let mut worker = Session::new("Code", PROJECT, None);
    worker.parent_session_id = Some(case.session);
    let worker = state.db.insert_session(&worker).unwrap();
    let other = state
        .db
        .insert_session(&Session::new("Code", PROJECT, None))
        .unwrap();
    let combine = |ids: &[SessionId]| crate::combine_runner::resolve_combine_model(state, ids);
    assert_eq!(combine(&[worker]).as_deref(), Some(PRIVATE));
    assert_eq!(combine(&[other, worker]).as_deref(), Some(PRIVATE));
    assert_eq!(combine(&[other]).as_deref(), Some(GENERAL));
}

#[tokio::test]
async fn a_private_handoff_uses_the_model_that_was_picked_and_never_another() {
    for (picked, expected) in [(None, PRIVATE), (Some(GENERAL), GENERAL)] {
        let case = case(Chat::Private, Set { general: true, private: true });
        let state = &case.fx.state;
        crate::dispatch_handoff::handoff_session(
            state,
            case.session,
            picked.map(String::from),
            false,
            false,
        )
        .await
        .unwrap();
        let asked = case.fx.model.asked.lock().unwrap().clone();
        let base = expected.split_once('/').map_or(expected, |(_, model)| model);
        assert!(!asked.is_empty() && asked.iter().all(|m| m.ends_with(base)), "{asked:?}");
        // The remembered General model is left alone.
        assert_eq!(crate::utility_choice::setting(state).as_deref(), Some(GENERAL));
    }
}

#[test]
fn a_recording_model_saved_as_private_is_not_used() {
    let case = case(Chat::Private, Set { general: true, private: false });
    let state = &case.fx.state;
    state
        .db
        .set_preference(PRIVATE_MODEL_PREF_KEY, "kilo/nvidia/some-model:free")
        .unwrap();
    assert_eq!(crate::utility_choice::private_setting(state), None);
    assert_eq!(crate::engine_switch::summary_model(state, case.session), None);
}

#[tokio::test]
async fn idle_shortening_of_a_private_bot_waits_for_the_private_model() {
    let case = case(Chat::Private, Set { general: true, private: false });
    let state = &case.fx.state;
    let bot = case.bot.clone().unwrap();
    let patch = BotPatch {
        auto_compact_on_idle: Some(true),
        ..Default::default()
    };
    state.db.update_bot(&bot.id, &patch).unwrap();
    let later = Utc::now() + Duration::hours(3);
    assert_eq!(crate::bot_compactor::sweep_idle_bot_compactions(state, later).await, 0);
    assert!(case.fx.model.asked.lock().unwrap().is_empty());
    state.db.set_preference(PRIVATE_MODEL_PREF_KEY, PRIVATE).unwrap();
    assert_eq!(crate::bot_compactor::sweep_idle_bot_compactions(state, later).await, 1);
}
