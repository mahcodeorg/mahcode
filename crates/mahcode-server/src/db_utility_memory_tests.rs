//! A memory is Private when a chat that wrote it is, also after that chat or its
//! bot is gone, and also for memories saved before origins were recorded.

use mahcode_core::{Message, Session, SessionId};

use crate::bot_context_test_support::{Fixture, PROJECT, fixture};
use crate::db::ToolCallRecord;
use crate::db_bots::BotRecord;
use crate::db_memories::{MemoryKind, MemoryScope, MemorySource, MemoryStatus, NewMemory};
use crate::db_utility::Section;

fn private_bot(fx: &Fixture) -> BotRecord {
    let bot = fx.bot("b1", false);
    fx.state
        .db
        .set_bot_section(&bot.id, Section::Private)
        .unwrap();
    bot
}

fn chat(fx: &Fixture, parent: Option<SessionId>) -> SessionId {
    let mut session = Session::new("Code", PROJECT, None);
    session.parent_session_id = parent;
    session.status = mahcode_core::SessionStatus::Idle;
    fx.state.db.insert_session(&session).unwrap()
}

fn memory(fx: &Fixture, source: MemorySource, evidence: &str, content: &str) -> String {
    fx.state
        .db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::Other,
            content: content.into(),
            evidence_json: evidence.into(),
            confidence: 0.8,
            status: MemoryStatus::Active,
            source,
        })
        .unwrap()
        .id
}

fn saved_by(fx: &Fixture, session: SessionId) -> String {
    let id = memory(fx, MemorySource::Agent, "[]", &format!("from {session}"));
    crate::privacy::tools::note_memory(&fx.state, Some(session), &id);
    id
}

#[test]
fn a_memory_follows_the_current_choice_of_the_chat_that_saved_it() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let worker = chat(&fx, Some(bot.session_id));
    let of_bot = saved_by(&fx, worker);
    let plain = saved_by(&fx, chat(&fx, None));
    let unknown = memory(&fx, MemorySource::User, "[]", "typed by hand");
    let db = &fx.state.db;
    assert!(db.memory_is_private(&of_bot));
    assert!(!db.memory_is_private(&plain));
    assert!(!db.memory_is_private(&unknown));

    db.set_bot_section(&bot.id, Section::General).unwrap();
    assert!(!db.memory_is_private(&of_bot));
}

#[test]
fn a_memory_stays_private_after_its_chats_and_bot_are_deleted() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let worker = chat(&fx, Some(bot.session_id));
    let deeper = chat(&fx, Some(worker));
    let ids = [bot.session_id, worker, deeper].map(|session| saved_by(&fx, session));
    let db = &fx.state.db;

    // A worker in the middle of the chain goes first, then the bot and its chat.
    db.delete_session(&worker).unwrap();
    assert!(ids.iter().all(|id| db.memory_is_private(id)));
    db.delete_bot(&bot.id).unwrap();
    let _ = db.delete_session(&bot.session_id);
    let _ = db.delete_session(&deeper);
    assert!(ids.iter().all(|id| db.memory_is_private(id)));
}

#[test]
fn a_deleted_general_chat_does_not_make_its_memory_private() {
    let fx = fixture();
    let session = chat(&fx, None);
    let id = saved_by(&fx, session);
    fx.state.db.delete_session(&session).unwrap();
    assert!(!fx.state.db.memory_is_private(&id));
}

#[test]
fn older_memories_are_traced_to_their_chats_where_that_is_possible() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let session = bot.session_id;
    let db = &fx.state.db;
    let reflected = memory(
        &fx,
        MemorySource::Reflection,
        &format!(r#"[{{"session_id":"{session}","note":"said so"}}]"#),
        "reflected",
    );
    let native = memory(&fx, MemorySource::Agent, "[]", "native");
    let mcp = memory(&fx, MemorySource::Agent, "[]", "over mcp");
    let of_bot = memory(&fx, MemorySource::Agent, "[]", "bot list");
    let confirmed = memory(&fx, MemorySource::Agent, "[]", "only confirmed");
    let untraced = memory(&fx, MemorySource::Agent, "[]", "no trace");
    db.note_bot_memory(&of_bot, &bot.id).unwrap();
    for (tool, result) in [
        ("memory", format!("Saved memory: [{native}] native")),
        (
            "mcp__local-mahcode__memory_remember",
            format!("{{\n  \"deduped\": false,\n  \"memory\": {{ \"id\": \"{mcp}\" }}\n}}"),
        ),
        (
            "mcp__local-mahcode__memory_remember",
            format!("{{\"deduped\": true, \"memory\": {{ \"id\": \"{confirmed}\" }}}}"),
        ),
    ] {
        db.insert_tool_call(&ToolCallRecord {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: session,
            message_id: None,
            tool_name: tool.into(),
            arguments: serde_json::json!({}),
            result: Some(result),
            is_error: false,
            duration_ms: None,
            created_at: chrono::Utc::now(),
        })
        .unwrap();
    }

    {
        let conn = db.lock();
        conn.execute_batch("DROP TABLE utility_memory_origins")
            .unwrap();
        super::migrate(&conn).unwrap();
    }
    for id in [reflected, native, mcp, of_bot] {
        assert!(db.memory_is_private(&id), "{id}");
    }
    assert!(!db.memory_is_private(&confirmed));
    assert!(!db.memory_is_private(&untraced));
}

#[test]
fn a_digest_leaves_out_what_a_private_chat_sent() {
    let fx = fixture();
    let bot = private_bot(&fx);
    let general = chat(&fx, None);
    let db = &fx.state.db;
    let own = Message::user(general, "my own words");
    db.insert_message(&own).unwrap();
    let sent = Message::user(general, "the bot's secret");
    db.insert_message(&sent).unwrap();
    db.set_message_origin(sent.id, bot.session_id).unwrap();

    let digest =
        crate::reflection::digest::build_session_digest(db, general, 10_000).unwrap();
    assert!(digest.text.contains("my own words"));
    assert!(!digest.text.contains("secret"), "{}", digest.text);
    assert_eq!(digest.user_message_count, 1);
}
