//! Unit tests for frame rate throttling and WebSocket message batching.

use std::time::Duration;

use mahcode_core::SystemEvent;
use mahcode_tui::{App, TuiWsClient, WsServerMessage};
use tokio::sync::mpsc;

use super::session_server_message::{ServerMessageContext, process_server_message};
use super::skill_refresh::SkillRefreshWorker;
use super::subagent_history::ChildHistoryWorker;
use super::{MIN_STREAM_FRAME_INTERVAL, should_render_frame};

#[test]
fn min_stream_frame_interval_is_30_millis() {
    assert_eq!(MIN_STREAM_FRAME_INTERVAL, Duration::from_millis(30));
}

#[test]
fn throttling_suppresses_rapid_draws_during_streaming_without_force() {
    // When dirty but force_draw is false and interval hasn't elapsed, do not draw.
    assert!(
        !should_render_frame(true, false, Duration::ZERO, MIN_STREAM_FRAME_INTERVAL),
        "zero elapsed time must be throttled"
    );
    assert!(
        !should_render_frame(
            true,
            false,
            Duration::from_millis(10),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "10ms elapsed must be throttled"
    );
    assert!(
        !should_render_frame(
            true,
            false,
            Duration::from_millis(29),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "29ms elapsed must be throttled"
    );

    // Once the minimum interval has elapsed, draw is permitted.
    assert!(
        should_render_frame(
            true,
            false,
            Duration::from_millis(30),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "30ms elapsed must allow draw"
    );
    assert!(
        should_render_frame(
            true,
            false,
            Duration::from_millis(100),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "100ms elapsed must allow draw"
    );

    // If not dirty, never draw regardless of elapsed time.
    assert!(
        !should_render_frame(
            false,
            false,
            Duration::from_millis(100),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "clean frame must not draw even if time elapsed"
    );
}

#[test]
fn user_interaction_forces_immediate_draw_with_zero_lag() {
    // User keystroke / mouse interaction sets force_draw = true, dirty = true.
    // This MUST render immediately even if 0ms elapsed since the previous draw.
    assert!(
        should_render_frame(true, true, Duration::ZERO, MIN_STREAM_FRAME_INTERVAL),
        "force_draw must draw immediately at 0ms elapsed"
    );
    assert!(
        should_render_frame(
            true,
            true,
            Duration::from_millis(1),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "force_draw must draw immediately at 1ms elapsed"
    );
    assert!(
        should_render_frame(
            true,
            true,
            Duration::from_millis(15),
            MIN_STREAM_FRAME_INTERVAL
        ),
        "force_draw must draw immediately mid-interval"
    );

    // If not dirty, force_draw alone does not draw an unchanged buffer.
    assert!(
        !should_render_frame(false, true, Duration::ZERO, MIN_STREAM_FRAME_INTERVAL),
        "not dirty must not draw even if force_draw is set"
    );
}

#[tokio::test]
async fn try_next_drains_all_buffered_messages() {
    let (tx, mut client, _cmd_rx) = TuiWsClient::test_channel();

    // Enqueue 4 messages into the channel buffer.
    tx.send(WsServerMessage::Pong).unwrap();
    tx.send(WsServerMessage::Subscribed { session_id: None })
        .unwrap();
    tx.send(WsServerMessage::Pong).unwrap();
    tx.send(WsServerMessage::Subscribed { session_id: None })
        .unwrap();

    // First message received via next()
    let first = client.next().await;
    assert_eq!(first, Some(WsServerMessage::Pong));

    // Drain remaining buffered messages via try_next()
    let mut drained = Vec::new();
    while let Ok(msg) = client.try_next() {
        drained.push(msg);
    }

    assert_eq!(drained.len(), 3);
    assert_eq!(drained[0], WsServerMessage::Subscribed { session_id: None });
    assert_eq!(drained[1], WsServerMessage::Pong);
    assert_eq!(drained[2], WsServerMessage::Subscribed { session_id: None });

    // Channel is now empty
    assert_eq!(
        client.try_next().unwrap_err(),
        tokio::sync::mpsc::error::TryRecvError::Empty
    );
}

#[tokio::test]
async fn batch_draining_server_messages_updates_app_state() {
    let (tx, mut client, cmd_rx) = TuiWsClient::test_channel();
    let sender = client.sender();
    drop(cmd_rx);

    let session_id = mahcode_core::SessionId::new();
    let message_id = mahcode_core::MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);

    // Push 3 token deltas into the channel
    for token in ["Hello", ", ", "world!"] {
        tx.send(WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: token.to_string(),
        }))
        .unwrap();
    }

    let (switch_tx, _switch_rx) = mpsc::unbounded_channel();
    let (catalog_tx, _catalog_rx) = mpsc::unbounded_channel();
    let (mcp_tx, _mcp_rx) = mpsc::unbounded_channel();
    let http_client = reqwest::Client::new();
    let mut status_event_revision = 0u64;
    let mut skill_refresh =
        SkillRefreshWorker::start(http_client.clone(), "http://127.0.0.1:4040".to_string());
    let mut child_history =
        ChildHistoryWorker::new(http_client.clone(), "http://127.0.0.1:4040".to_string());
    let mut pending_model_selections = std::collections::HashMap::new();
    let (quota_tx, _quota_rx) = mpsc::unbounded_channel();
    let mut quota_poller =
        super::quota::QuotaPoller::new(quota_tx, http_client.clone(), "http://127.0.0.1:4040".to_string());
    let mut active_session_saved_model = None;
    let mut active_session_model_overridden = false;

    let mut ctx = ServerMessageContext {
        app: &mut app,
        sender: &sender,
        switch_tx: &switch_tx,
        http_client: &http_client,
        base_url: "http://127.0.0.1:4040",
        catalog_tx: &catalog_tx,
        status_event_revision: &mut status_event_revision,
        skill_refresh: &mut skill_refresh,
        mcp_tx: &mcp_tx,
        child_history: &mut child_history,
        pending_model_selections: &mut pending_model_selections,
        quota_poller: &mut quota_poller,
        active_session_saved_model: &mut active_session_saved_model,
        active_session_model_overridden: &mut active_session_model_overridden,
    };

    // Receive first message and batch-drain the rest
    let first = client.next().await.expect("first message exists");
    process_server_message(&mut ctx, first);
    let mut drained_count = 0;
    while let Ok(msg) = client.try_next() {
        process_server_message(&mut ctx, msg);
        drained_count += 1;
    }

    assert_eq!(drained_count, 2);
    // Transcript has accumulated all 3 tokens into the active assistant message
    let item = app
        .transcript
        .items()
        .last()
        .expect("assistant item in transcript");
    match item {
        mahcode_tui::TranscriptItem::Assistant { content, .. } => {
            assert_eq!(content, "Hello, world!");
        }
        other => panic!("expected Assistant transcript item, found {other:?}"),
    }
}
