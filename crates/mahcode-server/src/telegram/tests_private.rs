//! Private chat: nothing of a private bot's chat reaches the app or another
//! personal bot, and the paired person is told before it is shown again.

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use mahcode_core::{
    Message, MessageId, Role, Session, SessionId, SessionStatus, SystemEvent,
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::{ANNA, BEN, Both, OWNER};
use crate::AppState;
use crate::db::ToolCallRecord;
use crate::db_bots::{BotCheckpointRecord, BotRecord};
use crate::db_memories::{MemoryKind, MemoryScope, MemorySource, MemoryStatus, NewMemory};
use crate::personal::BotPermissions;
use crate::personal::lock::blocks::{Block, BlockLog};
#[cfg(unix)]
use crate::scoped_tokens::ScopedMcpCaller;
use crate::privacy::gate::ROUTES;
use crate::privacy::switch::{NOW_PRIVATE, NOW_VISIBLE};
use crate::telegram::fake::{error, eventually};
use crate::telegram::tests::{handle_at, timing};

/// Stands for anything somebody said or a tool returned.
const MARK: &str = "zebrasecret";

fn router(state: &AppState) -> Router {
    crate::routes::build_unprotected_router(state.clone(), false)
}

async fn call(state: &AppState, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = tokio::time::timeout(Duration::from_secs(5), router(state).oneshot(request))
        .await
        .unwrap_or_else(|_| panic!("{uri} did not answer"))
        .unwrap();
    let status = response.status();
    let bytes = tokio::time::timeout(
        Duration::from_secs(5),
        axum::body::to_bytes(response.into_body(), usize::MAX),
    )
    .await
    .unwrap_or_else(|_| panic!("{uri} did not finish"))
    .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn set_private(both: &Both, bot: &BotRecord, private: bool, name: &str) -> (StatusCode, Value) {
    let uri = format!("/api/bots/{}/private", bot.id);
    let body = json!({ "private": private, "confirm_name": name });
    let (status, text) = call(&both.chat.state, Method::PUT, &uri, Some(body)).await;
    (status, serde_json::from_str(&text).unwrap_or_default())
}

async fn hide(both: &Both, bot: &BotRecord) {
    let (status, view) = set_private(both, bot, true, "").await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["private"], true);
}

fn is_private(both: &Both, bot: &BotRecord) -> bool {
    both.chat.state.db.is_private_bot(&bot.id).unwrap()
}

fn telegram_is_back(both: &Both) {
    both.pal.data.lock().unwrap().always.clear();
}

fn message(session: SessionId, role: Role, content: &str) -> Message {
    Message {
        id: MessageId::new(),
        session_id: session,
        role,
        content: content.into(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: Some(format!("{MARK} thinking")),
        token_usage: None,
        created_at: Utc::now(),
    }
}

/// A private bot's chat with the marker everywhere it can be.
struct Secrets {
    bot: BotRecord,
    child: SessionId,
    started: SessionId,
    plain: SessionId,
    memory: String,
    automation: String,
    ids: Vec<String>,
}

fn fill(both: &Both, bot: BotRecord) -> Secrets {
    let state = &both.chat.state;
    let db = &state.db;
    let say = |session: SessionId, role: Role| {
        let said = message(session, role, &format!("{MARK} said"));
        db.insert_message(&said).unwrap();
        said.id
    };
    say(bot.session_id, Role::User);
    let answer = say(bot.session_id, Role::Assistant);
    let tool = |id: &str, name: &str, arguments: Value| {
        db.insert_tool_call(&ToolCallRecord {
            id: id.into(),
            session_id: bot.session_id,
            message_id: Some(answer),
            tool_name: name.into(),
            arguments,
            result: Some(format!("{MARK} result")),
            is_error: false,
            duration_ms: None,
            created_at: Utc::now(),
        })
        .unwrap();
    };
    tool("read-1", "read", json!({ "path": format!("{MARK}.txt") }));
    db.insert_bot_checkpoint(&BotCheckpointRecord {
        id: "cp".into(),
        bot_id: Some(bot.id.clone()),
        session_id: bot.session_id,
        summary: format!("{MARK} summary"),
        tail_start_message_id: None,
        divider_message_id: None,
        compactor_model: "wirellm/main".into(),
        context_tokens_before: None,
        pending_external_seed: false,
        created_at: Utc::now().timestamp_millis(),
    })
    .unwrap();

    // A subagent, and a session the bot started in a project.
    let mut child = Session::new("Code", &bot.project_id, Some(bot.session_id));
    child.title = Some(format!("{MARK} child title"));
    let child = db.insert_session(&child).unwrap();
    say(child, Role::Assistant);
    let mut started = Session::new("Code", "p", None);
    started.title = Some(format!("{MARK} started title"));
    let started = db.insert_session(&started).unwrap();
    db.restrict_session(&started, &bot.id).unwrap();
    say(started, Role::Assistant);
    db.lock()
        .execute(
            "UPDATE sessions SET last_error = ?1, status = 'faulted' WHERE id IN (?2, ?3)",
            rusqlite::params![format!("{MARK} error"), bot.session_id.0, started.0],
        )
        .unwrap();

    // A visible session the bot sent something into.
    let mut plain = Session::new("Code", "p", None);
    plain.title = Some("Plain work".into());
    let plain = db.insert_session(&plain).unwrap();
    let sent = message(plain, Role::User, &format!("{MARK} forwarded"));
    let sent = Message { thinking: None, ..sent };
    crate::message_origin::register_pending_origin(sent.id, bot.session_id);
    db.insert_message(&sent).unwrap();

    let item = serde_json::from_value(json!({ "section": "key_facts", "text": format!("{MARK} fact") }));
    crate::bot_context_edit::add(state, &bot, crate::bot_context_edit::Editor::User, &item.unwrap())
        .unwrap_or_else(|_| panic!("context item"));
    let memory = db
        .insert_memory(NewMemory {
            scope: MemoryScope::Project,
            project_id: Some(bot.project_id.clone()),
            kind: MemoryKind::Other,
            content: format!("{MARK} remembered"),
            evidence_json: "[]".into(),
            confidence: 1.0,
            status: MemoryStatus::Active,
            source: MemorySource::Agent,
        })
        .unwrap()
        .id;
    let automation = crate::automations::parse_patch(
        json!({
            "name": format!("{MARK} name"),
            "prompt": format!("{MARK} prompt"),
            "project_id": bot.project_id,
            "target_bot_id": bot.id,
            "schedule": { "type": "interval", "every_seconds": 3600 },
        })
        .as_object()
        .unwrap(),
        false,
        &[],
    )
    .unwrap();
    let automation = crate::automations::create(state, automation, Utc::now()).unwrap().id;

    let workspace = db.ensure_primary_workspace(&bot.project_id).unwrap().id;
    let folder = db.get_project_by_id(&bot.project_id).unwrap().unwrap().path;
    std::fs::write(format!("{folder}/{MARK}.txt"), MARK).unwrap();

    db.add_lock_block(
        &bot.id,
        &Block { at: Utc::now().to_rfc3339(), tool: "read".into(), detail: format!("/home/{MARK}") },
    )
    .unwrap();

    let ids = vec![
        bot.id.clone(),
        bot.session_id.to_string(),
        bot.project_id.clone(),
        child.to_string(),
        started.to_string(),
        plain.to_string(),
        workspace,
        memory.clone(),
        automation.clone(),
    ];
    Secrets {
        bot,
        child,
        started,
        plain,
        memory,
        automation,
        ids,
    }
}

/// Every `GET` of every route, with every id that could lead to the chat.
/// Returns the addresses whose answer held the marker.
async fn crawl(state: &AppState, secrets: &Secrets) -> Vec<String> {
    let mut uris = std::collections::BTreeSet::new();
    for (pattern, _) in ROUTES {
        // Sockets and calls out to other machines.
        if ["/ws", "/quota", "/api/web", "/api/usage", "/api/mcp", "/api/v1/relay", "telegram"]
            .iter()
            .any(|skip| pattern.contains(skip))
            || pattern.ends_with("/wait")
            || pattern.ends_with("/wait_idle")
        {
            continue;
        }
        let parts: Vec<&str> = pattern.split('/').collect();
        if parts.iter().any(|p| p.starts_with('{')) {
            for id in &secrets.ids {
                let path: Vec<String> = parts
                    .iter()
                    .map(|p| match *p {
                        "{name}" => "note.txt".into(),
                        p if p.starts_with('{') => id.clone(),
                        p => p.to_string(),
                    })
                    .collect();
                uris.insert(path.join("/"));
            }
        } else {
            uris.insert((*pattern).to_string());
        }
    }
    let workspace = &secrets.ids[6];
    for uri in [
        format!("/api/sessions?search={MARK}"),
        format!("/api/v1/sessions?search={MARK}"),
        "/api/v1/sessions?status=failed".into(),
        format!("/api/memories?q={MARK}"),
        format!("/api/sessions/{}/messages?limit=5", secrets.bot.session_id),
        format!("/api/workspaces/{workspace}/files?q={MARK}"),
    ] {
        uris.insert(uri);
    }
    let mut leaks = Vec::new();
    for uri in uris {
        let (_, body) = call(state, Method::GET, &uri, None).await;
        // An error that repeats the address asked for says nothing new.
        let asked = uri.contains(MARK) && !body.starts_with(['{', '[']);
        if body.contains(MARK) && !asked {
            leaks.push(uri);
        }
    }
    leaks
}

#[tokio::test]
async fn no_route_gives_the_app_a_private_bots_words() {
    let both = Both::start().await;
    // No turn is sent, so the bot keeps the default lock on every system. It
    // also keeps the crawl from running this machine's `gh` in its folder.
    let nova = both.bot("Nova");
    let locked = crate::db_bots::BotPatch {
        permissions: Some(crate::personal::permissions::BotPermissions::new_bot()),
        ..Default::default()
    };
    both.chat.state.db.update_bot(&nova.id, &locked).unwrap();
    let secrets = fill(&both, nova);
    let state = &both.chat.state;
    // The search finds what it is meant to guard.
    let before = crawl(state, &secrets).await;
    for expected in ["/messages", "/context", "/blocked", "/api/memories", "/api/automations", "/api/bots"] {
        assert!(before.iter().any(|uri| uri.contains(expected)), "{expected}: {before:#?}");
    }

    hide(&both, &secrets.bot).await;
    let leaks = crawl(state, &secrets).await;
    assert!(leaks.is_empty(), "{leaks:#?}");

    let session = secrets.bot.session_id;
    let (status, history) =
        call(state, Method::GET, &format!("/api/sessions/{session}/messages"), None).await;
    assert_eq!(status, StatusCode::OK);
    let history: Value = serde_json::from_str(&history).unwrap();
    assert_eq!(history[0]["content"], "This bot is private");
    assert_eq!(history.as_array().unwrap().len(), 1);

    // Writing into the chat from the app is refused, stopping is not.
    for (uri, body) in [
        (format!("/api/v1/sessions/{session}/messages"), json!({ "content": "hi" })),
        (format!("/api/sessions/{session}/handoff"), json!({})),
        (
            "/api/sessions/combine".into(),
            json!({ "session_ids": [secrets.child, secrets.plain] }),
        ),
    ] {
        let (status, _) = call(state, Method::POST, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
    let (status, _) =
        call(state, Method::POST, &format!("/api/sessions/{session}/cancel"), None).await;
    assert_eq!(status, StatusCode::OK);
    // The form sends its stand-ins back: the timing changes, the words stay.
    let uri = format!("/api/automations/{}", secrets.automation);
    let form = json!({
        "name": "Private schedule",
        "prompt": "This bot is private",
        "schedule": { "type": "interval", "every_seconds": 7200 },
    });
    let (status, answer) = call(state, Method::PATCH, &uri, Some(form)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert!(!answer.contains(MARK), "{answer}");
    let kept = state.db.get_automation(&secrets.automation).unwrap().unwrap();
    assert_eq!(kept.prompt, format!("{MARK} prompt"));
    assert_eq!(kept.name, format!("{MARK} name"));
    assert!(answer.contains("7200"), "{answer}");
    // New words must not replace the hidden prompt.
    let (status, _) =
        call(state, Method::PATCH, &uri, Some(json!({ "prompt": "something else" }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, answer) =
        call(state, Method::PATCH, &uri, Some(json!({ "enabled": false }))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!answer.contains(MARK), "{answer}");

    let uri = format!("/api/bots/{}/blocked", secrets.bot.id);
    let (_, refused) = call(state, Method::GET, &uri, None).await;
    let refused: Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused[0]["tool"], "read");
    assert_eq!(refused[0]["detail"], "");
    assert!(refused[0]["at"].is_string());

    // Name, status and settings stay.
    let (_, bot) = call(state, Method::GET, &format!("/api/bots/{}", secrets.bot.id), None).await;
    let bot: Value = serde_json::from_str(&bot).unwrap();
    assert_eq!(bot["name"], "Nova");
    assert!(bot["latest_checkpoint"].is_null());
    assert!(bot["private"].as_bool().unwrap());
    let (_, list) = call(state, Method::GET, "/api/sessions", None).await;
    let list: Value = serde_json::from_str(&list).unwrap();
    let entry = |id: SessionId| {
        let found = list.as_array().unwrap().iter().find(|s| s["id"] == id.to_string());
        found.unwrap().clone()
    };
    assert_eq!(entry(session)["title"], "Nova");
    assert_eq!(entry(session)["status"], "faulted");
    assert_eq!(entry(session)["private"], true);
    assert_eq!(entry(secrets.started)["title"], "Private chat");
    assert_eq!(entry(secrets.plain)["title"], "Plain work");
    assert!(entry(secrets.plain)["private"].is_null());

    // Deleting the bot does not show what it started elsewhere.
    let (status, _) =
        call(state, Method::DELETE, &format!("/api/bots/{}", secrets.bot.id), None).await;
    assert_eq!(status, StatusCode::OK);
    let uri = format!("/api/sessions/{}/messages", secrets.started);
    let (_, history) = call(state, Method::GET, &uri, None).await;
    assert!(!history.contains(MARK), "{history}");
}

fn events(secrets: &Secrets) -> Vec<SystemEvent> {
    let session = secrets.bot.session_id;
    let message_id = MessageId::new();
    let text = || format!("{MARK} live");
    let mut events = vec![
        SystemEvent::SessionRenamed { session_id: session, title: text() },
        SystemEvent::CompactionCompleted {
            session_id: session,
            original_message_count: 2,
            compacted_message_count: 1,
            tokens_before: 10,
            tokens_after: 5,
            summary: Some(text()),
        },
        SystemEvent::ErrorOccurred { session_id: Some(session), message: text() },
        SystemEvent::QuestionRequested {
            session_id: session,
            message_id,
            call_id: "q".into(),
            question: text(),
            options: Vec::new(),
            multi: false,
        },
        SystemEvent::UserMessageAdded {
            session_id: secrets.plain,
            message_id,
            content: text(),
            origin_session_id: Some(session),
            origin_title: Some(text()),
            via: None,
        },
    ];
    for session_id in [session, secrets.child, secrets.started] {
        events.extend([
            SystemEvent::TokenDelta { session_id, message_id, delta: text() },
            SystemEvent::ThinkingDelta { session_id, message_id, delta: text() },
            SystemEvent::ToolStarted {
                session_id,
                message_id,
                call_id: "c".into(),
                tool_name: "read".into(),
                arguments: Some(json!({ "path": text() })),
            },
            SystemEvent::ToolCompleted {
                session_id,
                message_id,
                call_id: "c".into(),
                is_error: false,
                output: Some(text()),
                images: Vec::new(),
            },
            SystemEvent::UserMessageAdded {
                session_id,
                message_id,
                content: text(),
                origin_session_id: None,
                origin_title: None,
                via: Some("telegram".into()),
            },
            SystemEvent::SessionStatusChanged { session_id, status: SessionStatus::Idle },
        ]);
    }
    events
}

#[tokio::test]
async fn the_socket_carries_status_and_no_words() {
    let both = Both::start().await;
    let secrets = fill(&both, both.bot("Nova"));
    let state = both.chat.state.clone();
    hide(&both, &secrets.bot).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(&state);
    tokio::spawn(async move { axum::serve(listener, app).await });
    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://{address}/api/ws"))
        .await
        .unwrap();
    let send = |command: Value| {
        tokio_tungstenite::tungstenite::Message::Text(command.to_string().into())
    };
    let watched = [secrets.bot.session_id, secrets.child, secrets.started, secrets.plain];
    socket
        .send(send(json!({ "command": "watch", "session_ids": watched })))
        .await
        .unwrap();
    let mut seen = Vec::new();
    let read = async |seen: &mut Vec<String>, socket: &mut tokio_tungstenite::WebSocketStream<_>, until: &str| {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(5), socket.next()).await;
            let frame = next.expect(until).unwrap().unwrap().into_text().unwrap().to_string();
            let found = frame.contains(until);
            seen.push(frame);
            if found {
                break;
            }
        }
    };
    read(&mut seen, &mut socket, "\"watching\"").await;
    for event in events(&secrets) {
        state.event_bus.publish(event).unwrap();
    }
    socket
        .send(send(json!({
            "command": "send_message",
            "session_id": secrets.bot.session_id,
            "content": "from the app",
        })))
        .await
        .unwrap();
    state
        .event_bus
        .publish(SystemEvent::SessionIdle { session_id: secrets.plain })
        .unwrap();
    read(&mut seen, &mut socket, "session_idle").await;
    if !seen.iter().any(|f| f.contains("This bot is private\"}")) {
        read(&mut seen, &mut socket, "\"error\"").await;
    }
    let all = seen.join("\n");
    assert!(!all.contains(MARK), "{all}");
    assert!(all.contains("session_status_changed"), "{all}");
    assert!(all.contains("compaction_completed"), "{all}");
    assert!(all.contains("\"title\":\"Nova\""), "{all}");
    let said = state.db.list_messages(&secrets.bot.session_id).unwrap();
    assert!(!said.iter().any(|m| m.content == "from the app"));
}

/// The text a mahcode tool returns to `caller`.
async fn tool_output(state: &AppState, caller: Option<SessionId>, name: &str, arguments: Value) -> String {
    let params = json!({ "name": name, "arguments": arguments });
    let request = serde_json::from_value(
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params }),
    )
    .unwrap();
    let response = crate::mcp::handle_mcp_request_scoped(state, request, caller, None).await;
    serde_json::to_string(&response).unwrap()
}

#[tokio::test]
async fn tools_keep_other_personal_bots_out_and_project_bots_in() {
    let both = Both::start().await;
    let secrets = fill(&both, both.bot("Nova"));
    let state = &both.chat.state;
    hide(&both, &secrets.bot).await;
    let other = both.bot("Iris");
    let permissions = BotPermissions { mahcode: true, ..BotPermissions::new_bot() };
    state
        .db
        .update_bot(
            &other.id,
            &crate::db_bots::BotPatch { permissions: Some(permissions), ..Default::default() },
        )
        .unwrap();
    let project_bot = both.chat.bot("Atlas").session_id;

    let session = secrets.bot.session_id;
    let calls = [
        ("get_session_logs", json!({ "session_id": session })),
        ("get_session_logs", json!({ "session_id": secrets.plain })),
        ("search_sessions", json!({ "query": MARK })),
        ("search_sessions", json!({})),
        ("get_session_status", json!({ "session_id": session })),
        ("list_bots", json!({})),
        ("bot_get", json!({ "bot_id": secrets.bot.id })),
        ("bot_context_get", json!({ "bot_id": secrets.bot.id })),
        ("memory_search", json!({ "query": MARK, "session_id": secrets.plain })),
        ("memory_search", json!({ "query": MARK, "directory": state.db.get_project_by_id(&secrets.bot.project_id).unwrap().unwrap().path })),
    ];
    for (name, arguments) in &calls {
        let out = tool_output(state, Some(other.session_id), name, arguments.clone()).await;
        // A query handed back to its own sender is no leak.
        let out = out.replace(&format!("\"query\": \"{MARK}\""), "");
        assert!(!out.contains(MARK), "{name} {arguments}: {out}");
    }
    let listed = tool_output(state, Some(other.session_id), "list_bots", json!({})).await;
    assert!(!listed.contains(&secrets.bot.id), "{listed}");
    assert!(!listed.contains(&secrets.bot.session_id.to_string()), "{listed}");
    // Project Bots and outside clients see everything.
    for caller in [Some(project_bot), None] {
        for (name, arguments) in [&calls[0], &calls[1], &calls[7]] {
            let out = tool_output(state, caller, name, arguments.clone()).await;
            assert!(out.contains(MARK), "{name} {arguments}: {out}");
        }
        let out = tool_output(state, caller, "search_sessions", json!({})).await;
        assert!(out.contains(&format!("{MARK} child title")), "{out}");
        // The directory carries no chat text, but still lists the private bot.
        let out = tool_output(state, caller, "list_bots", json!({})).await;
        assert!(out.contains(&secrets.bot.id) && !out.contains(MARK), "{out}");
    }
    // The bot itself still reads its own chat and memories.
    let own = crate::privacy::Hidden::except(&state.db, Some(&secrets.bot.id));
    assert!(own.is_empty());
    assert!(!own.memory(&secrets.memory));
}

#[tokio::test]
async fn hiding_tells_the_person_and_retries_while_telegram_is_down() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    both.pal.always("sendMessage", error(500, "Internal Server Error"));
    let (_, view) = set_private(&both, &nova, true, "").await;
    assert_eq!(view["private"], true);
    assert_eq!(view["private_notice_pending"], true);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!both.to(ANNA).iter().any(|t| t == NOW_PRIVATE));

    telegram_is_back(&both);
    eventually("delivered", || !both.chat.state.db.told(&nova.id).unwrap()[0].private_due).await;
}

#[tokio::test]
async fn the_chat_is_revealed_only_after_telegram_took_the_notice() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    hide(&both, &nova).await;
    both.told(ANNA, NOW_PRIVATE).await;

    let (status, body) = set_private(&both, &nova, false, "nova").await;
    assert_eq!((status, &body["error"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("name_mismatch")));

    both.pal.always("sendMessage", error(500, "Internal Server Error"));
    let (status, body) = set_private(&both, &nova, false, "Nova").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body["message"].as_str().unwrap().starts_with("The chat stays private"), "{body}");
    assert!(is_private(&both, &nova));

    telegram_is_back(&both);
    let (status, view) = set_private(&both, &nova, false, "Nova").await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["private"], false);
    assert!(both.chat.state.db.told(&nova.id).unwrap().is_empty());
}

#[tokio::test]
async fn unpairing_does_not_skip_the_notice() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    hide(&both, &nova).await;
    // Paired while private: the greeting says so.
    both.pair(ANNA, &nova).await;
    assert!(both.told(ANNA, "You're paired").await.contains("can't see our messages"));
    both.write(ANNA, "/help");
    assert!(both.told(ANNA, "Just write").await.contains("can't see our messages"));
    both.personal().unpair(&nova.id).unwrap();

    both.pal.always("sendMessage", error(403, "Forbidden: bot was blocked by the user"));
    let (status, _) = set_private(&both, &nova, false, "Nova").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(is_private(&both, &nova));

    telegram_is_back(&both);
    let (status, _) = set_private(&both, &nova, false, "Nova").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!is_private(&both, &nova));
    both.told(ANNA, NOW_VISIBLE).await;
}

#[tokio::test]
async fn everybody_who_was_told_private_is_told_visible() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    hide(&both, &nova).await;
    both.personal().unpair(&nova.id).unwrap();
    both.pair(BEN, &nova).await;
    let (status, _) = set_private(&both, &nova, false, "Nova").await;
    assert_eq!(status, StatusCode::OK);
    both.told(ANNA, NOW_VISIBLE).await;
    both.told(BEN, NOW_VISIBLE).await;
    assert!(both.to(OWNER).is_empty());
}

#[tokio::test]
async fn nobody_paired_needs_only_the_name() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    hide(&both, &nova).await;
    let (status, _) = set_private(&both, &nova, false, "Nova").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!is_private(&both, &nova));
}

#[tokio::test]
async fn a_restart_keeps_the_setting_and_finishes_what_was_started() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    both.personal().set_enabled(false).await.unwrap();
    hide(&both, &nova).await;
    assert!(both.chat.state.db.told(&nova.id).unwrap()[0].private_due);

    // A new daemon on the same data: the notice goes out.
    both.chat.handle.stop();
    let handle = handle_at(both.chat.dir.path(), &both.chat.fake.url, timing());
    handle.attach(both.chat.state.clone());
    handle.personal().set_enabled(true).await.unwrap();
    both.told(ANNA, NOW_PRIVATE).await;
    assert!(is_private(&both, &nova));

    // Stopped between Telegram taking the notice and the reveal.
    handle.stop();
    let db = &both.chat.state.db;
    db.visible_notice_sent(&nova.id, ANNA).unwrap();
    assert!(is_private(&both, &nova));
    let handle = handle_at(both.chat.dir.path(), &both.chat.fake.url, timing());
    handle.attach(both.chat.state.clone());
    eventually("revealed", || !is_private(&both, &nova)).await;
    handle.stop();
}

#[tokio::test]
async fn project_bots_have_no_private_chat() {
    let both = Both::start().await;
    let atlas = both.chat.bot("Atlas");
    let (status, body) = set_private(&both, &atlas, true, "").await;
    assert_eq!((status, &body["error"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("personal_only")));
    let (_, view) = call(&both.chat.state, Method::GET, &format!("/api/bots/{}", atlas.id), None).await;
    assert!(!view.contains("private"), "{view}");
}

#[tokio::test]
async fn the_owners_notice_about_a_private_bot_names_no_path() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let iris = both.bot("Iris");
    hide(&both, &nova).await;
    BlockLog::new(&both.chat.state, &nova.id).record("read", &format!("/home/{MARK}"));
    BlockLog::new(&both.chat.state, &iris.id).record("read", "/home/visible-path");
    let told = |name: &str| {
        let sent = both.chat.fake.sent();
        sent.into_iter().map(|(_, text)| text).find(|t| t.starts_with(&format!("🔒 {name}")))
    };
    eventually("told", || told("Nova").is_some() && told("Iris").is_some()).await;
    let private = told("Nova").unwrap();
    assert!(private.ends_with("refused 1 attempt: read"), "{private}");
    assert!(told("Iris").unwrap().contains("/home/visible-path"));
}

/// Claude Code's path: the locked tools are served over `/api/mcp` and run
/// before mahcode's own tool checks.
// Unix only: a locked bot's tools; Windows refuses its turns.
#[cfg(unix)]
#[tokio::test]
async fn locked_tools_over_mcp_do_not_reach_another_bot() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let iris = both.bot("Iris");
    hide(&both, &nova).await;
    let db = &both.chat.state.db;
    let folder = db.get_project_by_id(&nova.project_id).unwrap().unwrap().path;
    let file = format!("{folder}/diary.txt");
    std::fs::write(&file, MARK).unwrap();
    let read = |session: SessionId, path: String| {
        let caller = ScopedMcpCaller { session_id: session, allowed_tools: vec!["read".to_string()].into() };
        let request = serde_json::from_value(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "read", "arguments": { "path": path } },
        }))
        .unwrap();
        let state = both.chat.state.clone();
        async move {
            let response =
                crate::mcp::handle_mcp_request_scoped(&state, request, None, Some(&caller)).await;
            serde_json::to_string(&response).unwrap()
        }
    };
    let own = read(nova.session_id, file.clone()).await;
    assert!(own.contains(MARK), "{own}");
    let other = read(iris.session_id, file).await;
    assert!(!other.contains(MARK), "{other}");
    assert!(other.contains("outside this bot's folder"), "{other}");
}
