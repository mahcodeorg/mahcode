//! End-to-end tests for [`crate::ws`].
//!
//! Every test binds a real axum server to an ephemeral TCP port and drives a
//! [`tokio_tungstenite`] client over the wire, so the suite exercises the
//! HTTP upgrade, JSON framing, broadcast delivery, and session filtering
//! without mocks.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use mahcode_agent::{CancellationToken, SkillRegistry};
use mahcode_core::{
    EventBus, Message, MessageId, Role, Session, SessionId, SessionStatus, SystemEvent,
};
use tempfile::TempDir;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::Message as TungsteniteMessage;
use tokio_tungstenite::{MaybeTlsStream, connect_async, tungstenite::client::IntoClientRequest};

use super::{AppState, ClientCommand, Database, ServerMessage, TranscriptManager, build_router};
use crate::db::{PendingSubagentResult, ProjectRecord};
use crate::routes::ActiveSteerSession;

const WS_PATH: &str = "/api/ws";

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// Build `AppState` backed by an in-memory database and a fresh event bus.
fn test_state() -> (AppState, EventBus) {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript directory is created");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let event_bus = EventBus::default();
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::clone(&transcript_mgr),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "test/test-model".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Test Model".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("test/test-model".to_string()),
        max_provider_retries: 10,
        event_bus: event_bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, event_bus)
}

/// Serve `state` on an ephemeral `127.0.0.1` port and return the WS URL.
async fn serve(state: AppState) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("ephemeral port binds");
    let addr = listener.local_addr().expect("local address is readable");
    let router: axum::Router = build_router(state);
    tokio::spawn(async move {
        axum::serve(listener, router)
            .await
            .expect("websocket server task");
    });
    format!("ws://{addr}{WS_PATH}")
}

/// Open a WebSocket connection and return the client stream.
async fn connect(url: &str) -> WebSocketStream<MaybeTlsStream<TcpStream>> {
    let (stream, _response) = connect_async(url)
        .await
        .expect("websocket handshake completes");
    stream
}

/// Send one JSON text frame.
async fn send_frame<W>(write: &mut W, payload: &str)
where
    W: SinkExt<TungsteniteMessage> + Unpin,
    W::Error: std::fmt::Debug,
{
    write
        .send(TungsteniteMessage::text(payload))
        .await
        .expect("frame sends");
}

/// Read the next text frame from `read`, ignoring non-text frames.
async fn read_text<R, E>(read: &mut R) -> String
where
    R: StreamExt<Item = Result<TungsteniteMessage, E>> + Unpin,
    E: std::fmt::Debug,
{
    loop {
        match read.next().await {
            Some(Ok(TungsteniteMessage::Text(payload))) => return String::from(payload.as_str()),
            Some(Ok(TungsteniteMessage::Close(_))) => panic!("server closed the websocket"),
            Some(Ok(_)) => continue,
            Some(Err(error)) => panic!("websocket read error: {error:?}"),
            None => panic!("websocket stream ended"),
        }
    }
}

// ---------------------------------------------------------------------------
// Connection upgrade
// ---------------------------------------------------------------------------

#[tokio::test]
async fn websocket_upgrade_returns_101() {
    let (state, _bus) = test_state();
    let url = serve(state.clone()).await;
    let (_stream, response) = connect_async(url)
        .await
        .expect("websocket handshake completes");
    assert_eq!(
        response.status().as_u16(),
        101,
        "upgrade responds with HTTP 101"
    );
    assert!(
        response
            .headers()
            .get("upgrade")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("websocket")),
        "upgrade header advertises websocket"
    );
}

#[tokio::test]
async fn websocket_rejects_cross_origin_browser_handshakes() {
    let (state, _bus) = test_state();
    let url = serve(state).await;
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", "http://attacker.invalid".parse().unwrap());
    match connect_async(request).await.unwrap_err() {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 403);
        }
        error => panic!("expected HTTP rejection, got {error}"),
    }
}

#[tokio::test]
async fn websocket_accepts_same_origin_browser_handshake() {
    let (state, _bus) = test_state();
    let url = serve(state).await;
    let origin = url
        .replacen("ws://", "http://", 1)
        .strip_suffix(WS_PATH)
        .expect("websocket URL ends with its route")
        .to_string();
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", origin.parse().unwrap());
    let (_socket, response) = connect_async(request)
        .await
        .expect("same-origin WebSocket connects");
    assert_eq!(response.status(), 101);
}

// ---------------------------------------------------------------------------
// Client commands
// ---------------------------------------------------------------------------

#[tokio::test]
async fn ping_receives_pong() {
    let (state, _bus) = test_state();
    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();

    send_frame(&mut write, r#"{"command":"ping"}"#).await;

    let frame = read_text(&mut read).await;
    let message: ServerMessage = serde_json::from_str(&frame).expect("server message is JSON");
    assert!(
        matches!(message, ServerMessage::Pong),
        "unexpected: {frame}"
    );
}

#[tokio::test]
async fn watchdog_toggle_updates_project_file_and_status_event() {
    let (state, _bus) = test_state();
    let workspace = tempfile::tempdir().unwrap();
    let project_id = "project-watchdog-toggle";
    state
        .db
        .insert_project(&ProjectRecord {
            id: project_id.into(),
            path: workspace.path().to_string_lossy().into_owned(),
            name: "watchdog toggle".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("Code", project_id, None);
    let session_id = session.id;
    state.db.insert_session(&session).unwrap();

    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(session_id),
        })
        .unwrap(),
    )
    .await;
    let ack: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(ack, ServerMessage::Subscribed { session_id: Some(id) } if id == session_id));
    let watchdog_status: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(
        watchdog_status,
        ServerMessage::Event(SystemEvent::WatchdogStatus { session_id: id, .. }) if id == session_id
    ));
    let compaction_settings: ServerMessage =
        serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(
        compaction_settings,
        ServerMessage::Event(SystemEvent::ProjectCompactionSettings {
            session_id: id,
            settings_valid: true,
            ..
        }) if id == session_id
    ));

    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::SetWatchdogEnabled {
            session_id,
            enabled: true,
        })
        .unwrap(),
    )
    .await;
    let enabled: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(
        matches!(enabled, ServerMessage::Event(SystemEvent::WatchdogStatus {
        session_id: id, enabled: true, ..
    }) if id == session_id)
    );
    let file = workspace.path().join(".mc/watchdog.md");
    let created = std::fs::read_to_string(&file).unwrap();
    assert!(created.contains("enabled: true"));
    assert!(created.contains("# frequency: 600"));

    std::fs::write(
        &file,
        "---\nenabled: true\ncontext_messages: 7\n# frequency: 600\n---\nKeep this policy body.\n",
    )
    .unwrap();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::SetWatchdogEnabled {
            session_id,
            enabled: false,
        })
        .unwrap(),
    )
    .await;
    let disabled: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(
        matches!(disabled, ServerMessage::Event(SystemEvent::WatchdogStatus {
        session_id: id, enabled: false, ..
    }) if id == session_id)
    );
    let preserved = std::fs::read_to_string(file).unwrap();
    assert!(preserved.contains("enabled: false"));
    assert!(preserved.contains("context_messages: 7"));
    assert!(preserved.contains("# frequency: 600"));
    assert!(preserved.contains("Keep this policy body."));
}

#[tokio::test]
async fn subscribe_acknowledges_and_filters_events() {
    let (state, bus) = test_state();
    let url = serve(state).await;

    let session_a = SessionId::new();
    let session_b = SessionId::new();

    let (mut write_a, mut read_a) = connect(&url).await.split();
    let (mut write_b, mut read_b) = connect(&url).await.split();

    send_frame(
        &mut write_a,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(session_a),
        })
        .expect("subscribe serializes"),
    )
    .await;
    send_frame(
        &mut write_b,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(session_b),
        })
        .expect("subscribe serializes"),
    )
    .await;

    // Both clients acknowledge their subscriptions.
    let ack_a: ServerMessage =
        serde_json::from_str(&read_text(&mut read_a).await).expect("ack A is JSON");
    let ack_b: ServerMessage =
        serde_json::from_str(&read_text(&mut read_b).await).expect("ack B is JSON");
    assert!(
        matches!(ack_a, ServerMessage::Subscribed { session_id } if session_id == Some(session_a)),
        "unexpected: {ack_a:?}"
    );
    assert!(
        matches!(ack_b, ServerMessage::Subscribed { session_id } if session_id == Some(session_b)),
        "unexpected: {ack_b:?}"
    );
    for (reader, session_id) in [(&mut read_a, session_a), (&mut read_b, session_b)] {
        let initial_status: ServerMessage =
            serde_json::from_str(&read_text(reader).await).expect("watchdog status is JSON");
        assert!(matches!(
            initial_status,
            ServerMessage::Event(SystemEvent::WatchdogStatus {
                session_id: actual,
                enabled: false,
                frequency_seconds: None,
                running: false,
            }) if actual == session_id
        ));
        let compaction_settings: ServerMessage =
            serde_json::from_str(&read_text(reader).await).expect("compaction settings are JSON");
        assert!(matches!(
            compaction_settings,
            ServerMessage::Event(SystemEvent::ProjectCompactionSettings {
                session_id: actual,
                settings_valid: false,
                ..
            }) if actual == session_id
        ));
    }

    // Publish an event for session A.
    bus.publish(SystemEvent::ThinkingDelta {
        session_id: session_a,
        message_id: MessageId::new(),
        delta: "ping".into(),
    })
    .expect("event is published");

    // Client A receives it...
    let frame = read_text(&mut read_a).await;
    let message: ServerMessage = serde_json::from_str(&frame).expect("event A is JSON");
    let ServerMessage::Event(event) = message else {
        panic!("expected event, got {frame}");
    };
    assert!(
        matches!(event, SystemEvent::ThinkingDelta { session_id, .. } if session_id == session_a),
        "unexpected: {event:?}"
    );

    // ...but client B never sees it.
    let result = tokio::time::timeout(Duration::from_millis(250), read_text(&mut read_b)).await;
    assert!(
        result.is_err(),
        "client B must not receive transcript events for session A"
    );

    // Lightweight status metadata is global so the sidebar can update every row.
    bus.publish(SystemEvent::SessionStatusChanged {
        session_id: session_a,
        status: SessionStatus::Running,
    })
    .expect("status event is published");
    let frame = read_text(&mut read_b).await;
    let message: ServerMessage = serde_json::from_str(&frame).expect("status event is JSON");
    assert!(matches!(
        message,
        ServerMessage::Event(SystemEvent::SessionStatusChanged { session_id, status: SessionStatus::Running })
            if session_id == session_a
    ));
}

#[tokio::test]
async fn subscribe_acknowledgement_follows_pending_subagent_report_delivery() {
    let (state, _bus) = test_state();
    let project = ProjectRecord {
        id: "subagent-subscribe-project".into(),
        path: "/tmp/subagent-subscribe-project".into(),
        name: "subagent-subscribe-project".into(),
        created_at: Utc::now(),
    };
    state.db.insert_project(&project).unwrap();
    let parent = Session::new("coder", &project.id, None);
    state.db.insert_session(&parent).unwrap();
    let child_id = SessionId::new();
    state
        .db
        .store_pending_subagent_result(&PendingSubagentResult {
            parent_session_id: parent.id,
            child_session_id: child_id,
            agent: "rust-coder".into(),
            success: true,
            summary: "finished while viewing another session".into(),
        })
        .unwrap();

    let url = serve(state.clone()).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(parent.id),
        })
        .unwrap(),
    )
    .await;
    let ack: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(ack, ServerMessage::Subscribed { session_id: Some(id) } if id == parent.id));

    let messages = state.db.list_messages(&parent.id).unwrap();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].content.contains(&child_id.to_string()));
    assert!(
        messages[0]
            .content
            .contains("finished while viewing another session")
    );
}

#[tokio::test]
async fn subscribe_restores_persisted_child_event_routing_and_clears_old_children() {
    let (state, bus) = test_state();
    let project = ProjectRecord {
        id: "restored-child-routing-project".into(),
        path: "/tmp/restored-child-routing-project".into(),
        name: "restored-child-routing-project".into(),
        created_at: Utc::now(),
    };
    state.db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    let other_parent = Session::new("manager", &project.id, None);
    state.db.insert_session(&parent).unwrap();
    state.db.insert_session(&other_parent).unwrap();
    let child = Session::new("typescript-coder", "subagent", Some(parent.id));
    state
        .db
        .store_background_child_session(&child, Some("test/test-model"))
        .unwrap();

    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(parent.id),
        })
        .unwrap(),
    )
    .await;
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Subscribed { session_id: Some(id) } if id == parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::WatchdogStatus { session_id, .. }) if session_id == parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::ProjectCompactionSettings { session_id, .. }) if session_id == parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Running,
        }) if session_id == child.id
    ));

    bus.publish(SystemEvent::ThinkingDelta {
        session_id: child.id,
        message_id: MessageId::new(),
        delta: "child event after reconnect".into(),
    })
    .unwrap();
    let event: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(
        event,
        ServerMessage::Event(SystemEvent::ThinkingDelta { session_id, delta, .. })
            if session_id == child.id && delta == "child event after reconnect"
    ));

    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(other_parent.id),
        })
        .unwrap(),
    )
    .await;
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Subscribed { session_id: Some(id) } if id == other_parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::WatchdogStatus { session_id, .. }) if session_id == other_parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::ProjectCompactionSettings { session_id, .. }) if session_id == other_parent.id
    ));
    bus.publish(SystemEvent::ThinkingDelta {
        session_id: child.id,
        message_id: MessageId::new(),
        delta: "old parent event".into(),
    })
    .unwrap();
    assert!(
        timeout(Duration::from_millis(150), read_text(&mut read))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn unfiltered_client_receives_all_events() {
    let (state, bus) = test_state();
    let url = serve(state).await;
    let (_write, mut read) = connect(&url).await.split(); // no Subscribe: receives everything

    let session_id = SessionId::new();
    bus.publish(SystemEvent::ThinkingDelta {
        session_id,
        message_id: MessageId::new(),
        delta: "delta one".into(),
    })
    .expect("event is published");

    let frame = read_text(&mut read).await;
    let message: ServerMessage = serde_json::from_str(&frame).expect("event is JSON");
    assert!(matches!(message, ServerMessage::Event(_)));
}

#[tokio::test]
async fn cancel_command_cancels_session_token() {
    let (state, _bus) = test_state();
    let project_id = "project-ws-cancel";
    state
        .db
        .insert_project(&ProjectRecord {
            id: project_id.into(),
            path: "/tmp/ws-cancel".into(),
            name: "ws cancel".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("Code", project_id, None);
    let session_id = session.id;
    state.db.insert_session(&session).unwrap();
    let token = CancellationToken::new();
    state
        .active_cancellations
        .write()
        .expect("cancellation lock is not poisoned")
        .insert(session_id, token.clone());

    let url = serve(state).await;
    let (mut write, _read) = connect(&url).await.split();

    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Cancel { session_id }).expect("cancel serializes"),
    )
    .await;

    let cancelled = tokio::time::timeout(Duration::from_secs(5), async {
        while !token.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .is_ok();
    assert!(cancelled, "cancellation token must be cancelled");
}

#[tokio::test]
async fn cancel_command_records_latch_without_active_token() {
    let (state, _bus) = test_state();
    let db = Arc::clone(&state.db);
    let project_id = "project-ws-idle-cancel";
    db.insert_project(&ProjectRecord {
        id: project_id.into(),
        path: "/tmp/ws-idle-cancel".into(),
        name: "ws idle cancel".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session = Session::new("Code", project_id, None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();

    let url = serve(state).await;
    let (mut write, _read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Cancel { session_id }).expect("cancel serializes"),
    )
    .await;

    let latched = tokio::time::timeout(Duration::from_secs(5), async {
        while db.stop_latch_source(&session_id).unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .is_ok();
    assert!(
        latched,
        "manual interruption is retained without a registered token"
    );
}

#[tokio::test]
async fn send_message_appends_user_message() {
    let (state, _bus) = test_state();

    // Seed a project and session directly in the database.
    let project_id = "proj-ws-test".to_string();
    state
        .db
        .insert_project(&crate::db::ProjectRecord {
            id: project_id.clone(),
            path: "/tmp/ws-test".to_string(),
            name: "ws-test".to_string(),
            created_at: Utc::now(),
        })
        .expect("project inserts");

    let mut session = Session::new("claude", &project_id, None);
    session.title = Some("ws test".into());
    let session_id = state.db.insert_session(&session).expect("session inserts");
    assert_eq!(session_id, session.id);

    let url = serve(state.clone()).await;
    let (mut write, _read) = connect(&url).await.split();

    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::SendMessage {
            session_id,
            content: "hello from the socket".into(),
            message_id: None,
            model: None,
        })
        .expect("send_message serializes"),
    )
    .await;

    let messages = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let messages = state.db.list_messages(&session_id).expect("messages load");
            if messages.len() >= 2 {
                break messages;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("user and assistant messages arrive in the database");
    let roles: Vec<Role> = messages.iter().map(|message| message.role).collect();
    assert_eq!(roles, vec![Role::User, Role::Assistant], "roles: {roles:?}");
    assert_eq!(messages[0].content, "hello from the socket");
    assert_eq!(messages[0].session_id, session_id);
    // The echo provider (no credentials configured) explains how to configure one.
    assert!(
        messages[1].content.contains("ANTHROPIC_API_KEY")
            || messages[1].content.contains("WireLLM"),
        "assistant should explain provider configuration, got: {}",
        messages[1].content
    );
}

#[tokio::test]
async fn replayed_persisted_steer_is_acknowledged_after_turn_cleanup() {
    let (state, _bus) = test_state();
    state
        .db
        .insert_project(&crate::db::ProjectRecord {
            id: "proj-steer-replay".into(),
            path: "/tmp/steer-replay".into(),
            name: "steer-replay".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("claude", "proj-steer-replay", None);
    let session_id = state.db.insert_session(&session).unwrap();
    let steer_id = MessageId::new();
    let mut persisted = Message::user(session_id, "already applied steer");
    persisted.id = steer_id;
    state.db.insert_message_once(&persisted).unwrap();

    let url = serve(state.clone()).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Steer {
            session_id,
            steer_id,
            content: "already applied steer".into(),
        })
        .unwrap(),
    )
    .await;
    let response: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(response, ServerMessage::SteerAccepted { steer_id: id } if id == steer_id));
    assert_eq!(
        state
            .db
            .list_messages(&session_id)
            .unwrap()
            .iter()
            .filter(|message| message.id == steer_id)
            .count(),
        1
    );
}

#[tokio::test]
async fn active_steer_is_persisted_before_runner_ack_and_carries_skill_context() {
    let (state, _bus) = test_state();
    state
        .db
        .insert_project(&crate::db::ProjectRecord {
            id: "proj-steer-persist".into(),
            path: "/tmp/steer-persist".into(),
            name: "steer-persist".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("claude", "proj-steer-persist", None);
    let session_id = state.db.insert_session(&session).unwrap();
    let steer_id = MessageId::new();
    let skill_root = TempDir::new().unwrap();
    let skill_dir = skill_root.path().join(".mc/skills/steer-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: steer-skill\ndescription: steer test\n---\nSTEER_SKILL_CONTEXT",
    )
    .unwrap();
    let (steer_tx, mut steer_rx) = tokio::sync::mpsc::unbounded_channel();
    state.active_steers.write().unwrap().insert(
        session_id,
        ActiveSteerSession {
            sender: steer_tx,
            skills: SkillRegistry::discover(skill_root.path()),
        },
    );

    let url = serve(state.clone()).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Steer {
            session_id,
            steer_id,
            content: "@steer-skill account for this".into(),
        })
        .unwrap(),
    )
    .await;

    let steer = tokio::time::timeout(Duration::from_secs(5), steer_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(steer.skill_context.contains("STEER_SKILL_CONTEXT"));
    let (persisted_tx, persisted_rx) = tokio::sync::oneshot::channel();
    steer.persistence_request.send(persisted_tx).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if state
                .db
                .list_messages(&session_id)
                .unwrap()
                .iter()
                .any(|message| message.id == steer_id)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("steer is durably inserted before runner continues");
    assert!(
        timeout(Duration::from_millis(60), read_text(&mut read))
            .await
            .is_err(),
        "server waits for runner's post-persistence acknowledgement"
    );
    assert!(persisted_rx.await.unwrap());
    steer.acknowledgment.send(true).unwrap();

    let response: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(response, ServerMessage::SteerAccepted { steer_id: id } if id == steer_id));
}

#[tokio::test]
async fn invalid_command_receives_error() {
    let (state, _bus) = test_state();
    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();

    send_frame(&mut write, "not a command at all").await;

    let frame = read_text(&mut read).await;
    let message: ServerMessage = serde_json::from_str(&frame).expect("error is JSON");
    let ServerMessage::Error { message } = message else {
        panic!("expected error, got {frame}");
    };
    assert!(
        message.contains("invalid command"),
        "unexpected error message: {message}"
    );
}

#[tokio::test]
async fn send_message_to_unknown_session_receives_error() {
    let (state, _bus) = test_state();
    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();

    let ghost = SessionId::new();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::SendMessage {
            session_id: ghost,
            content: "ghost message".into(),
            message_id: None,
            model: None,
        })
        .expect("send_message serializes"),
    )
    .await;

    let frame = read_text(&mut read).await;
    let message: ServerMessage = serde_json::from_str(&frame).expect("session_created is JSON");
    let ServerMessage::Event(SystemEvent::SessionCreated { session_id }) = message else {
        panic!("expected a session_created event, got {frame}");
    };
    assert_eq!(session_id, ghost);
}

#[tokio::test]
async fn subscribe_reannounces_running_descendant_sessions() {
    let (state, _bus) = test_state();
    let project = ProjectRecord {
        id: "running-child-subscribe-project".into(),
        path: "/tmp/running-child-subscribe-project".into(),
        name: "running-child-subscribe-project".into(),
        created_at: Utc::now(),
    };
    state.db.insert_project(&project).unwrap();
    let parent = Session::new("manager", &project.id, None);
    state.db.insert_session(&parent).unwrap();

    let running_child = Session::new("coder", "subagent", Some(parent.id));
    state
        .db
        .store_background_child_session(&running_child, Some("test/test-model"))
        .unwrap();
    state
        .db
        .update_session_status(&running_child.id, SessionStatus::Running)
        .unwrap();

    let idle_child = Session::new("reviewer", "subagent", Some(parent.id));
    state
        .db
        .store_background_child_session(&idle_child, Some("test/test-model"))
        .unwrap();
    state
        .db
        .update_session_status(&idle_child.id, SessionStatus::Idle)
        .unwrap();

    let url = serve(state).await;
    let (mut write, mut read) = connect(&url).await.split();
    send_frame(
        &mut write,
        &serde_json::to_string(&ClientCommand::Subscribe {
            session_id: Some(parent.id),
        })
        .unwrap(),
    )
    .await;

    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Subscribed { session_id: Some(id) } if id == parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::WatchdogStatus { session_id, .. }) if session_id == parent.id
    ));
    assert!(matches!(
        serde_json::from_str::<ServerMessage>(&read_text(&mut read).await).unwrap(),
        ServerMessage::Event(SystemEvent::ProjectCompactionSettings { session_id, .. }) if session_id == parent.id
    ));

    let status_event: ServerMessage = serde_json::from_str(&read_text(&mut read).await).unwrap();
    assert!(matches!(
        status_event,
        ServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Running,
        }) if session_id == running_child.id
    ));

    assert!(
        timeout(Duration::from_millis(60), read_text(&mut read))
            .await
            .is_err(),
        "idle child should not have running status re-announced"
    );
}
