//! A fork of a chat written by the app's own write paths stays a working chat:
//! it opens, pages, continues, compacts and forks again.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use base64::Engine;
use chrono::Utc;
use mahcode_core::{Message, MessageId, SessionId, SessionStatus, TokenUsage};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use rusqlite::params;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::bot_context::{ContextItem, Mutation};
use crate::db_bot_context::WriteMeta;
use crate::routes::{AppState, ConfiguredModel, build_router};
use crate::routes_bots_tests::build_test_state;
use crate::{MessageRecord, ProjectRecord, ToolCallRecord};

/// Answers every request with one line and keeps what it was asked.
#[derive(Debug, Default)]
struct Scripted {
    requests: Mutex<Vec<String>>,
}

#[async_trait]
impl LlmProvider for Scripted {
    fn provider_name(&self) -> &'static str {
        "scripted"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(format!("{request:?}"));
        let chunks = [
            StreamChunk::Content("- scripted answer".into()),
            StreamChunk::Done(None),
        ];
        Ok(Box::pin(futures_util::stream::iter(chunks.map(Ok))))
    }
}

struct Fixture {
    state: AppState,
    router: Router,
    provider: Arc<Scripted>,
    dir: TempDir,
}

fn fixture() -> Fixture {
    let dir = TempDir::new().expect("temp dir");
    let provider = Arc::new(Scripted::default());
    let mut state = build_test_state(dir.path());
    state.provider = Some(provider.clone());
    state.default_model = Some("mock/model".into());
    state.models = [(
        "mock/model".to_string(),
        ConfiguredModel {
            name: None,
            context_window_tokens: None,
            vision: None,
        },
    )]
    .into();
    let path = dir.path().join("proj-a");
    std::fs::create_dir_all(&path).unwrap();
    state
        .db
        .insert_project(&ProjectRecord {
            id: "proj-a".into(),
            path: path.to_string_lossy().into_owned(),
            name: "proj-a".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let router = build_router(state.clone());
    Fixture {
        state,
        router,
        provider,
        dir,
    }
}

async fn call(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(body) => {
            builder = builder.header("content-type", "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, bytes.to_vec())
}

async fn call_json(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, bytes) = call(router, method, uri, body).await;
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[derive(Clone, Copy)]
enum Kind {
    Project,
    Personal,
    Plain,
}

struct Chat {
    session: SessionId,
    bot: Option<String>,
}

async fn create(f: &Fixture, kind: Kind) -> Chat {
    let (uri, body) = match kind {
        Kind::Project => (
            "/api/projects/proj-a/bots",
            json!({ "name": "Source", "model": "mock/model", "keep_recent_turns": 1 }),
        ),
        Kind::Personal => {
            let folder = f.dir.path().join("personal-source");
            std::fs::create_dir_all(&folder).unwrap();
            (
                "/api/personal-bots",
                json!({ "name": "Source", "model": "mock/model", "keep_recent_turns": 1,
                        "folder": folder.to_string_lossy() }),
            )
        }
        Kind::Plain => (
            "/api/sessions",
            json!({ "project_id": "proj-a", "agent": "coder", "title": "Source" }),
        ),
    };
    let (status, created) = call_json(&f.router, Method::POST, uri, Some(body)).await;
    assert!(status.is_success(), "{created}");
    let bot = (!matches!(kind, Kind::Plain)).then(|| created["id"].as_str().unwrap().to_string());
    let session = match &bot {
        Some(_) => created["session_id"].as_str(),
        None => created["id"].as_str(),
    };
    let session: SessionId = session.unwrap().parse().unwrap();
    if let Some(id) = &bot {
        // Private bots are closed to these requests.
        let record = f.state.db.get_bot(id).unwrap().unwrap();
        f.state.db.set_bot_private(&record, false).unwrap();
    }
    Chat { session, bot }
}

/// Upload an image the way the app does: its URL and path.
async fn attach(f: &Fixture, session: SessionId) -> (String, String) {
    let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nbytes");
    let (status, record) = call_json(
        &f.router,
        Method::POST,
        &format!("/api/sessions/{session}/attachments"),
        Some(json!({ "data": png })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{record}");
    let name = record["name"].as_str().unwrap();
    (
        format!("/api/sessions/{session}/attachments/{name}"),
        record["path"].as_str().unwrap().to_string(),
    )
}

/// Five turns with a tool call, a message from another chat and one from
/// Telegram. Returns the message ids.
fn write_history(f: &Fixture, session: SessionId, url: &str, path: &str) -> Vec<MessageId> {
    let db = &f.state.db;
    let mut ids = Vec::new();
    for turn in 0..5 {
        let user = Message::user(session, format!("question {turn} {url} {path}"));
        if turn == 4 {
            crate::message_origin::register_pending_via(user.id, "telegram");
        }
        db.insert_message(&user).unwrap();
        if turn == 3 {
            assert!(db.set_message_origin(user.id, SessionId::new()).unwrap());
        }
        let mut answer = Message::assistant(session, format!("answer {turn}"));
        answer.thinking = Some("thinking".into());
        answer.token_usage = Some(TokenUsage {
            input_tokens: 10,
            ..Default::default()
        });
        db.insert_message(&answer).unwrap();
        db.insert_tool_call(&ToolCallRecord {
            id: format!("call_{turn}_{session}"),
            session_id: session,
            message_id: Some(answer.id),
            tool_name: "read".into(),
            arguments: json!({ "path": path }),
            result: Some(format!("read {path}")),
            is_error: false,
            duration_ms: Some(5),
            created_at: Utc::now(),
        })
        .unwrap();
        ids.extend([user.id, answer.id]);
    }
    ids
}

fn item(id: &str, source: &MessageId) -> ContextItem {
    ContextItem {
        id: id.into(),
        section: "facts".into(),
        text: format!("fact {id}"),
        status: "active".into(),
        pinned: false,
        edited_by: "bot".into(),
        source_message_id: Some(source.to_string()),
        source_quote: Some("question".into()),
        created_at: 1,
        updated_at: 1,
        confirmed_at: None,
    }
}

/// A kept item, a deleted one, the bookmark and a delivered note.
fn write_context(f: &Fixture, bot: &str, messages: &[MessageId]) {
    let db = &f.state.db;
    let bookmark = messages[6].to_string();
    let write = |note: bool, mutation: Mutation| {
        let meta = WriteMeta {
            actor: "bot",
            trigger: "manual",
            bookmark: Some((&bookmark, 7)),
            note,
            undoes: None,
            completes_build: true,
        };
        db.context_write(bot, meta, |_| Ok(vec![mutation])).unwrap();
    };
    let add = |after: ContextItem| Mutation {
        action: "add",
        before: None,
        after: Some(after),
        quote: None,
    };
    let kept = uuid::Uuid::new_v4().to_string();
    let gone = uuid::Uuid::new_v4().to_string();
    write(false, add(item(&kept, &messages[0])));
    write(false, add(item(&gone, &messages[2])));
    write(
        true,
        Mutation {
            action: "delete",
            before: Some(item(&gone, &messages[2])),
            after: None,
            quote: None,
        },
    );
    let pending = db.context_pending_notes(bot).unwrap();
    assert!(!pending.is_empty());
    let seqs: Vec<i64> = pending.iter().map(|(seq, _)| *seq).collect();
    db.context_mark_delivered(&seqs, &messages[8].to_string())
        .unwrap();
}

async fn compact(f: &Fixture, chat: &Chat) {
    let outcome = match &chat.bot {
        Some(bot) => crate::bot_compactor::compact_bot_session(&f.state, bot).await,
        None => crate::bot_compactor::compact_session_locked(&f.state, chat.session, None).await,
    }
    .expect("compaction");
    assert!(!outcome.noop);
}

/// Everything the chat shows, read two messages at a time.
fn paged(f: &Fixture, session: SessionId) -> Vec<MessageRecord> {
    let mut all: Vec<MessageRecord> = Vec::new();
    loop {
        let before = all.first().map(|m| m.id);
        let (mut page, more) = f
            .state
            .db
            .list_messages_page(&session, 2, before.as_ref())
            .unwrap();
        page.append(&mut all);
        all = page;
        if !more {
            return all;
        }
    }
}

/// History with each chat's own id written as `SELF` and message refs as
/// positions, so a fork and its source compare equal.
fn picture(f: &Fixture, chat: &Chat) -> Value {
    let db = &f.state.db;
    let session = chat.session;
    let messages = paged(f, session);
    assert_eq!(messages.len(), db.list_messages(&session).unwrap().len());
    let at = |id: Option<&str>| {
        id.map(|id| {
            messages
                .iter()
                .position(|m| m.id.to_string() == id)
                .unwrap_or_else(|| panic!("dangling message reference {id}"))
        })
    };
    let own = |text: &str| text.replace(&session.to_string(), "SELF");
    let vias = db.list_message_vias(session).unwrap();
    let origins = db.list_message_origins_for_session(session).unwrap();
    let rows: Vec<Value> = messages
        .iter()
        .map(|m| {
            let calls: Vec<Value> = m
                .tool_calls
                .iter()
                .map(|c| {
                    json!([
                        c.tool_name,
                        own(&c.arguments.to_string()),
                        c.result.as_deref().map(own)
                    ])
                })
                .collect();
            json!([
                format!("{:?}", m.role),
                own(&m.content),
                m.thinking,
                m.token_usage,
                m.created_at,
                calls,
                vias.get(&m.id),
                origins.get(&m.id).map(|id| id.to_string()),
            ])
        })
        .collect();
    let checkpoint = db.latest_bot_checkpoint(&session).unwrap().map(|cp| {
        json!([
            own(&cp.summary),
            at(cp.tail_start_message_id.as_deref()),
            at(cp.divider_message_id.as_deref()),
            db.checkpoint_context_snapshot(&cp.id).unwrap(),
        ])
    });
    let history = crate::dispatch::load_session_history(db, &session).unwrap();
    let sent: Vec<String> =
        crate::bot_compactor::apply_bot_checkpoint_to_native_history(&f.state, session, history)
            .iter()
            .map(|m| own(&m.content))
            .collect();
    let context = chat.bot.as_deref().map(|bot| {
        let items: Vec<Value> = db
            .context_items(bot)
            .unwrap()
            .iter()
            .map(|i| json!([i.text, at(i.source_message_id.as_deref())]))
            .collect();
        let changes: Vec<Value> = db
            .context_changes(bot, 100)
            .unwrap()
            .iter()
            .map(|c| {
                let item = c.after.as_ref().or(c.before.as_ref()).unwrap();
                assert_eq!(item.id, c.item_id);
                json!([c.action, at(item.source_message_id.as_deref())])
            })
            .collect();
        let state = db.context_state(bot).unwrap();
        let notes: Vec<Value> = db
            .context_delivered_notes(bot)
            .unwrap()
            .iter()
            .map(|(id, line)| json!([at(Some(id)), line]))
            .collect();
        json!([
            items,
            changes,
            at(state.bookmark_message_id.as_deref()),
            state.built,
            notes
        ])
    });
    json!({ "rows": rows, "checkpoint": checkpoint, "sent": sent, "context": context })
}

async fn fork(f: &Fixture, chat: &Chat, name: &str) -> Chat {
    let (status, forked) = match &chat.bot {
        Some(bot) => {
            let folder = f.dir.path().join(format!("folder-{name}"));
            std::fs::create_dir_all(&folder).unwrap();
            let personal = f.state.db.get_bot(bot).unwrap().unwrap().kind
                == crate::personal::BotKind::Personal;
            let mut body = json!({ "name": name });
            if personal {
                body["folder"] = json!(folder.to_string_lossy());
            }
            call_json(
                &f.router,
                Method::POST,
                &format!("/api/bots/{bot}/fork"),
                Some(body),
            )
            .await
        }
        None => {
            let uri = format!("/api/sessions/{}/fork", chat.session);
            call_json(&f.router, Method::POST, &uri, None).await
        }
    };
    assert!(status.is_success(), "fork failed: {forked}");
    let session = match &chat.bot {
        Some(_) => forked["session_id"].as_str(),
        None => forked["id"].as_str(),
    };
    Chat {
        session: session.unwrap().parse().unwrap(),
        bot: chat
            .bot
            .as_ref()
            .map(|_| forked["id"].as_str().unwrap().to_string()),
    }
}

/// The same chat, in rows of its own.
async fn assert_copy(f: &Fixture, source: &Chat, copy: &Chat, attachment: &str) {
    assert_eq!(picture(f, source), picture(f, copy));
    let source_ids: Vec<MessageId> = paged(f, source.session).iter().map(|m| m.id).collect();
    for message in paged(f, copy.session) {
        assert!(!source_ids.contains(&message.id));
    }
    let uri = format!("/api/sessions/{}/messages?limit=3", copy.session);
    let (status, opened) = call_json(&f.router, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let name = attachment.rsplit('/').next().unwrap();
    let uri = format!("/api/sessions/{}/attachments/{name}", copy.session);
    let (status, bytes) = call(&f.router, Method::GET, &uri, None).await;
    assert_eq!(
        (status, bytes),
        (StatusCode::OK, b"\x89PNG\r\n\x1a\nbytes".to_vec())
    );
}

/// A user's message and the turn that answers it.
async fn send_and_wait(f: &Fixture, session: SessionId, text: &str) {
    let lock = f.state.db.turn_lock(session);
    let _turn = lock.lock().await;
    crate::dispatch::dispatch_turn_locked(
        f.state.clone(),
        session,
        vec![(text.to_string(), Some(MessageId::new()))],
        Some("mock/model".into()),
        None,
        None,
    )
    .await;
    let messages = f.state.db.list_messages(&session).unwrap();
    // A compaction may follow the reply and put its divider after it.
    let reply = messages
        .iter()
        .rev()
        .find(|m| !m.content.starts_with("[mahcode:bot-checkpoint]"));
    assert_eq!(reply.unwrap().content, "- scripted answer");
    let status = f.state.db.get_session(&session).unwrap().unwrap().status;
    assert_eq!(status, SessionStatus::Idle);
}

async fn a_fork_is_a_working_chat(kind: Kind) {
    let f = fixture();
    let source = create(&f, kind).await;
    let (url, path) = attach(&f, source.session).await;
    let messages = write_history(&f, source.session, &url, &path);
    if let Some(bot) = &source.bot {
        write_context(&f, bot, &messages);
    }
    compact(&f, &source).await;
    if let Some(bot) = &source.bot {
        let checkpoint = f
            .state
            .db
            .latest_bot_checkpoint(&source.session)
            .unwrap()
            .unwrap();
        f.state
            .db
            .context_set_limit_cycle(bot, &checkpoint.id)
            .unwrap();
    }

    let first = fork(&f, &source, "first").await;
    assert_copy(&f, &source, &first, &url).await;
    if let Some(bot) = &first.bot {
        let checkpoint = f
            .state
            .db
            .latest_bot_checkpoint(&first.session)
            .unwrap()
            .unwrap();
        assert!(checkpoint.pending_external_seed);
        let cycle = f.state.db.context_state(bot).unwrap().limit_cycle;
        assert_eq!(cycle, Some(checkpoint.id));
    }

    send_and_wait(&f, first.session, "next in the fork").await;
    let request = {
        let requests = f.provider.requests.lock().unwrap();
        let found = requests
            .iter()
            .rev()
            .find(|r| r.contains("next in the fork"));
        found.expect("the model was asked").clone()
    };
    assert!(request.contains("question 4"), "{request}");
    assert!(!request.contains(&format!("attachments/{}", source.session)));
    compact(&f, &first).await;

    let second = fork(&f, &first, "second").await;
    assert_copy(&f, &first, &second, &url).await;
    send_and_wait(&f, second.session, "next in the second fork").await;
}

#[tokio::test]
async fn a_forked_project_bot_is_a_working_chat() {
    a_fork_is_a_working_chat(Kind::Project).await;
}

#[tokio::test]
async fn a_forked_personal_bot_is_a_working_chat() {
    a_fork_is_a_working_chat(Kind::Personal).await;
}

#[tokio::test]
async fn a_forked_session_is_a_working_chat() {
    a_fork_is_a_working_chat(Kind::Plain).await;
}

#[tokio::test]
async fn a_fork_of_a_restricted_session_stays_restricted() {
    let f = fixture();
    let bot = create(&f, Kind::Personal).await.bot.unwrap();
    let source = create(&f, Kind::Plain).await;
    f.state.db.restrict_session(&source.session, &bot).unwrap();
    let copy = fork(&f, &source, "copy").await;
    assert_eq!(f.state.db.governing_bot(&copy.session).unwrap(), Some(bot));
}

fn counts(f: &Fixture) -> Vec<i64> {
    let conn = f.state.db.lock();
    [
        "projects",
        "sessions",
        "bots",
        "messages",
        "tool_calls",
        "bot_checkpoints",
        "bot_privacy",
    ]
    .iter()
    .map(|table| {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        conn.query_row(&sql, params![], |row| row.get(0)).unwrap()
    })
    .collect()
}

#[tokio::test]
async fn a_failed_fork_leaves_nothing_and_says_so_plainly() {
    for kind in [Kind::Project, Kind::Personal, Kind::Plain] {
        let f = fixture();
        let source = create(&f, kind).await;
        let (url, path) = attach(&f, source.session).await;
        write_history(&f, source.session, &url, &path);
        let before = counts(&f);
        f.state
            .db
            .lock()
            .execute_batch(
                "CREATE TRIGGER broken BEFORE INSERT ON tool_calls \
                 BEGIN SELECT RAISE(ABORT, 'broken on purpose'); END;",
            )
            .unwrap();

        let (uri, body) = match &source.bot {
            Some(bot) => {
                let folder = f.dir.path().join("folder-copy");
                std::fs::create_dir_all(&folder).unwrap();
                (
                    format!("/api/bots/{bot}/fork"),
                    Some(json!({ "name": "copy", "folder": folder.to_string_lossy() })),
                )
            }
            None => (format!("/api/sessions/{}/fork", source.session), None),
        };
        let (status, error) = call_json(&f.router, Method::POST, &uri, body).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(error["error"], "fork_failed");
        let shown = error["message"].as_str().unwrap();
        assert!(
            !shown.contains("SQLite") && !shown.contains("broken"),
            "{shown}"
        );
        assert_eq!(counts(&f), before);
        let attachments = f.state.transcript_mgr.all_attachments_dir();
        assert_eq!(std::fs::read_dir(attachments).unwrap().count(), 1);
    }
}
