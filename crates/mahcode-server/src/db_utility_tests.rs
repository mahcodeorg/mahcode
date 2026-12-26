//! Which section a chat belongs to, including after the Private bot or chat it
//! came from is gone.

use mahcode_core::{Session, SessionId};

use super::Section;
use crate::bot_context_test_support::{Fixture, PROJECT, fixture};
use crate::db_bots::BotRecord;

fn private_bot(fx: &Fixture) -> BotRecord {
    let bot = fx.bot("b1", false);
    fx.state
        .db
        .set_bot_section(&bot.id, Section::Private)
        .unwrap();
    bot
}

fn chat(fx: &Fixture, parent: Option<SessionId>, owner: Option<SessionId>) -> SessionId {
    let mut session = Session::new("Code", PROJECT, None);
    session.parent_session_id = parent;
    let id = fx.state.db.insert_session(&session).unwrap();
    if let Some(owner) = owner {
        fx.state.db.set_session_owner(&id, Some(&owner)).unwrap();
    }
    id
}

fn section(fx: &Fixture, id: SessionId) -> Section {
    fx.state.db.session_section(&id).unwrap()
}

#[test]
fn a_bot_its_subagents_and_the_sessions_it_starts_follow_its_choice() {
    let fx = fixture();
    let bot = fx.bot("b1", false);
    let sub = chat(&fx, Some(bot.session_id), None);
    let owned = chat(&fx, None, Some(bot.session_id));
    let deeper = chat(&fx, Some(owned), None);
    let alone = chat(&fx, None, None);
    for id in [bot.session_id, sub, owned, deeper, alone] {
        assert_eq!(section(&fx, id), Section::General);
    }

    fx.state
        .db
        .set_bot_section(&bot.id, Section::Private)
        .unwrap();
    for id in [bot.session_id, sub, owned, deeper] {
        assert_eq!(section(&fx, id), Section::Private);
    }
    assert_eq!(section(&fx, alone), Section::General);
    assert_eq!(fx.state.db.sessions_section(&[alone, sub]), Section::Private);

    fx.state
        .db
        .set_bot_section(&bot.id, Section::General)
        .unwrap();
    assert_eq!(section(&fx, deeper), Section::General);
}

#[test]
fn deleting_a_private_bot_keeps_its_chats_private() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let owned = chat(&fx, None, Some(bot.session_id));
    fx.state.db.delete_bot(&bot.id).unwrap();
    assert_eq!(section(&fx, bot.session_id), Section::Private);
    assert_eq!(section(&fx, owned), Section::Private);

    // Then its chat goes too: what it started stays Private.
    fx.state.db.delete_session(&bot.session_id).unwrap();
    assert_eq!(section(&fx, owned), Section::Private);
}

#[test]
fn deleting_the_chat_of_a_private_bot_keeps_what_it_started_private() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let owned = chat(&fx, None, Some(bot.session_id));
    let deeper = chat(&fx, None, Some(owned));
    fx.state.db.delete_session(&bot.session_id).unwrap();
    assert_eq!(section(&fx, owned), Section::Private);
    assert_eq!(section(&fx, deeper), Section::Private);
}

#[test]
fn deleting_a_general_bot_changes_nothing() {
    let fx = fixture();
    let bot = fx.bot("b1", false);
    let owned = chat(&fx, None, Some(bot.session_id));
    fx.state.db.delete_session(&bot.session_id).unwrap();
    assert_eq!(section(&fx, owned), Section::General);
}

#[test]
fn a_chat_made_from_a_private_one_stays_private() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let derived = chat(&fx, None, None);
    fx.state
        .db
        .carry_section(&bot.session_id, &derived)
        .unwrap();
    assert_eq!(section(&fx, derived), Section::Private);
}

#[test]
fn deleting_the_whole_project_of_a_private_bot_works() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let owned = chat(&fx, None, Some(bot.session_id));
    chat(&fx, Some(owned), None);
    fx.state.db.delete_project(PROJECT).unwrap();
    assert!(fx.state.db.get_session(&owned).unwrap().is_none());
}
