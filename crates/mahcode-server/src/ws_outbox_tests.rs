use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::routing::get;
use futures_util::{FutureExt, Sink, SinkExt, StreamExt};
use mahcode_core::{MessageId, SessionId, SystemEvent};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as ClientMessage;

use super::channel;

#[test]
fn bytes_are_counted_until_written() {
    let (outbox, mut receiver) = channel(100);
    outbox.send("abcd".into()).unwrap();
    outbox.send("ef".into()).unwrap();
    assert_eq!(outbox.queued_bytes(), 6);

    let first = receiver.try_recv().unwrap();
    assert_eq!(outbox.queued_bytes(), 6, "in flight still counts");
    receiver.written(first.len());
    assert_eq!(outbox.queued_bytes(), 2);
}

#[test]
fn overflow_fails_the_send_and_stays_signalled() {
    let (outbox, mut receiver) = channel(8);
    let early = outbox.overflowed();
    outbox.send("12345678".into()).unwrap();
    assert!(outbox.overflowed().now_or_never().is_none());

    assert!(outbox.send("9".into()).is_err());
    assert!(early.now_or_never().is_some(), "a waiter from before");
    assert!(outbox.overflowed().now_or_never().is_some(), "and after");

    let queued = receiver.try_recv().unwrap();
    receiver.written(queued.len());
    assert!(outbox.send("a".into()).is_err(), "no gap after overflow");
    assert!(receiver.try_recv().is_err());
}

#[test]
fn overflow_through_a_clone_signals_the_original() {
    let (outbox, _receiver) = channel(4);
    let clone = outbox.clone();
    outbox.send("1234".into()).unwrap();
    assert!(clone.send("5".into()).is_err());
    assert!(outbox.overflowed().now_or_never().is_some());
    assert!(outbox.send(String::new()).is_err());
}

#[test]
fn an_oversized_message_passes_an_empty_queue() {
    let (outbox, mut receiver) = channel(4);
    outbox.send("0123456789".into()).unwrap();
    assert!(outbox.overflowed().now_or_never().is_none());
    let length = receiver.try_recv().unwrap().len();
    receiver.written(length);
    outbox.send("0123456789".into()).unwrap();
}

/// A socket that accepts nothing, like one whose peer stopped reading.
struct StalledSink;

impl Sink<Message> for StalledSink {
    type Error = ();
    fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Pending
    }
    fn start_send(self: Pin<&mut Self>, _: Message) -> Result<(), ()> {
        Ok(())
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Pending
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Pending
    }
}

#[tokio::test]
async fn a_stuck_writer_can_be_aborted_and_frees_the_queue() {
    let (outbox, receiver) = channel(8);
    let writer = tokio::spawn(receiver.write_to(StalledSink));
    outbox.send("12345".into()).unwrap();
    tokio::task::yield_now().await;
    assert_eq!(outbox.queued_bytes(), 5, "the stuck payload still counts");
    assert!(outbox.send("6789".into()).is_err());

    writer.abort();
    assert!(writer.await.unwrap_err().is_cancelled());
    assert!(outbox.tx.is_closed(), "the receiver and its queue are gone");
}

const TEST_LIMIT: usize = 256 * 1024;
const DEADLINE: Duration = Duration::from_secs(30);

async fn connect(
    url: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    // A reply proves the connection task runs and listens to the event bus.
    socket
        .send(ClientMessage::text(r#"{"command":"ping"}"#))
        .await
        .unwrap();
    let reply = socket.next().await.unwrap().unwrap();
    assert!(reply.to_text().unwrap().contains("pong"));
    socket
}

#[tokio::test]
async fn a_client_that_never_reads_is_disconnected_and_others_keep_receiving() {
    let state = crate::ws_tests::test_state().0;
    let (ended_tx, mut ended) = mpsc::unbounded_channel();
    let served = state.clone();
    let app = Router::new().route(
        "/ws",
        get(move |upgrade: WebSocketUpgrade| {
            let state = served.clone();
            let ended = ended_tx.clone();
            async move {
                upgrade.on_upgrade(move |socket| async move {
                    crate::ws::connection_task(socket, state, TEST_LIMIT).await;
                    let _ = ended.send(());
                })
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let mut stalled = connect(&url).await;
    let mut reader = connect(&url).await;

    let event = SystemEvent::TokenDelta {
        session_id: SessionId::new(),
        message_id: MessageId::new(),
        delta: "x".repeat(32 * 1024),
    };
    // One event at a time, so only the stalled client falls behind. The bound
    // is far above what the kernel's socket buffers can absorb.
    let publish_and_read = async |reader: &mut tokio_tungstenite::WebSocketStream<_>| {
        state.event_bus.publish(event.clone()).unwrap();
        let frame = tokio::time::timeout(DEADLINE, reader.next())
            .await
            .expect("the reading client stalled")
            .unwrap()
            .unwrap();
        assert!(frame.to_text().unwrap().contains("token_delta"));
    };
    let mut disconnected = false;
    for _ in 0..4096 {
        publish_and_read(&mut reader).await;
        if ended.try_recv().is_ok() {
            disconnected = true;
            break;
        }
    }
    assert!(disconnected, "the stalled connection task never ended");

    publish_and_read(&mut reader).await;
    assert!(ended.try_recv().is_err(), "only one connection ended");

    // What the kernel had buffered drains, then the socket is closed.
    tokio::time::timeout(DEADLINE, async {
        while let Some(Ok(frame)) = stalled.next().await {
            assert!(!frame.is_close(), "nothing can be queued after overflow");
        }
    })
    .await
    .expect("the stalled client's socket stayed open");
}
