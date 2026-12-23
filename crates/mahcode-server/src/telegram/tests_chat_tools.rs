//! `send_telegram` permissions and limits, the bot charter and the catalog.

use std::str::FromStr;

use mahcode_core::{Session, SessionId};
use serde_json::{Map, Value, json};

use super::{Chat, OWNER};
use crate::telegram::tool;

fn args(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

async fn call(chat: &Chat, value: Value, caller: Option<SessionId>) -> Result<Value, String> {
    tool::call(&chat.state, &args(value), caller).await
}

#[tokio::test]
async fn a_known_caller_only_sends_as_itself_and_workers_cannot() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let owl = chat.bot("Owl");
    call(&chat, json!({ "text": "hi" }), Some(fox.session_id))
        .await
        .unwrap();
    assert_eq!(chat.replies(), ["🦊 <b>Fox</b>\nhi"]);

    let worker = SessionId::from_str(&uuid::Uuid::new_v4().to_string()).unwrap();
    let mut session = Session::new("Code", "p", None);
    session.id = worker;
    chat.state.db.insert_session(&session).unwrap();
    for value in [
        json!({ "text": "x" }),
        json!({ "text": "x", "bot_id": fox.id }),
    ] {
        let refused = call(&chat, value, Some(worker)).await.unwrap_err();
        assert!(refused.contains("only a Project Bot"), "{refused}");
    }
    for value in [
        json!({ "text": "x", "bot_id": owl.id }),
        json!({ "text": "x", "session_id": owl.session_id.to_string() }),
    ] {
        let refused = call(&chat, value, Some(fox.session_id)).await.unwrap_err();
        assert!(refused.contains("as yourself"), "{refused}");
    }
    assert!(call(&chat, json!({ "text": "x" }), None).await.is_err());
    call(&chat, json!({ "text": "named", "bot_id": owl.id }), None)
        .await
        .unwrap();
    let by_session = json!({ "text": "too", "session_id": owl.session_id.to_string() });
    call(&chat, by_session, None).await.unwrap();
    assert_eq!(chat.replies().len(), 3);
}

#[tokio::test]
async fn off_bots_are_refused_and_sending_is_rate_limited() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.switch(&fox, false, false);
    let off = call(&chat, json!({ "text": "x" }), Some(fox.session_id))
        .await
        .unwrap_err();
    assert!(off.contains("switched off"), "{off}");
    chat.switch(&fox, true, false);
    for _ in 0..10 {
        call(&chat, json!({ "text": "x" }), Some(fox.session_id))
            .await
            .unwrap();
    }
    let limited = call(&chat, json!({ "text": "x" }), Some(fox.session_id))
        .await
        .unwrap_err();
    assert!(limited.contains("rate limit"), "{limited}");
    assert_eq!(chat.replies().len(), 10);
    chat.handle.unlink(OWNER).unwrap();
    let owl = chat.bot("Owl");
    assert!(
        call(&chat, json!({ "text": "x" }), Some(owl.session_id))
            .await
            .is_err()
    );
}

/// The MCP catalog is also built into every native session.
#[tokio::test]
async fn mcp_and_native_sessions_both_get_the_tool() {
    let chat = Chat::start().await;
    let catalog = crate::mcp::handle_tools_list(&chat.state).to_string();
    assert!(catalog.contains("\"send_telegram\""));
    assert!(
        crate::native_mcp::tools(&chat.state)
            .iter()
            .any(|t| t.name() == "mcp__local-mahcode__send_telegram")
    );
    let fox = chat.bot("Fox");
    let result = crate::mcp::call_tool(
        &chat.state,
        "send_telegram",
        args(json!({ "text": "from native" })),
        fox.session_id,
    )
    .await
    .unwrap();
    assert_eq!(result["isError"], false, "{result}");
}

#[tokio::test]
async fn the_charter_line_follows_the_switches() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let note = |chat: &Chat| {
        let context =
            crate::engine_prompt::bot_prompt_context(&chat.state, fox.session_id).unwrap();
        crate::engine_prompt::format_bot_prompt_note(&context, fox.session_id)
    };
    let plain = "- Telegram: use `send_telegram` when the user asks to be told there. They can reply to it.\n";
    assert!(note(&chat).contains(plain), "{}", note(&chat));
    assert_eq!(note(&chat), note(&chat));
    chat.switch(&fox, true, true);
    assert!(
        note(&chat)
            .contains("told there, or for something important while they're away. They can reply")
    );
    chat.switch(&fox, false, true);
    assert!(!note(&chat).contains("Telegram"));
    chat.switch(&fox, true, false);
    chat.handle.set_enabled(false).await.unwrap();
    assert!(!note(&chat).contains("Telegram"));
    chat.handle.set_enabled(true).await.unwrap();
    chat.handle.unlink(OWNER).unwrap();
    assert!(!note(&chat).contains("Telegram"));
}
