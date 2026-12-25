//! The daemon's send path toward a tunnel that is not being written out.

use std::collections::HashSet;

use futures_util::FutureExt;
use tokio::sync::mpsc;

use super::{Link, TUNNEL_CONTROL_BYTES, TUNNEL_DATA_BYTES};
use crate::byte_queue::{self, ByteReceiver};
use crate::relay_client::RelayHandle;
use crate::relay_client::session::{Channel, StreamCtx};
use crate::relay_proto::frame::{Frame, FrameType};
use crate::relay_proto::inner::{Inner, chunk_count};
use crate::relay_proto::noise::{Handshake, Purpose, prologue, public_key};

fn link() -> (Link, ByteReceiver<Vec<u8>>) {
    let (out, rx) = byte_queue::channel(TUNNEL_DATA_BYTES, TUNNEL_CONTROL_BYTES);
    let link = Link {
        out,
        pending: Default::default(),
        next_req: Default::default(),
        machine_id: "m".into(),
    };
    (link, rx)
}

fn channel() -> Channel {
    let (device, daemon) = ([1_u8; 32], [2_u8; 32]);
    let prologue = prologue("m", Purpose::Connect);
    let mut client = Handshake::initiator(&device, &public_key(&daemon), &prologue).unwrap();
    let mut server = Handshake::responder(&daemon, &prologue).unwrap();
    server.read(&client.write().unwrap()).unwrap();
    server.write().unwrap();
    Channel::new(server.finish().unwrap().0)
}

fn context(link: &Link, stream_id: u32) -> StreamCtx {
    let (ended, _) = mpsc::unbounded_channel();
    StreamCtx {
        handle: RelayHandle::default(),
        link: link.clone(),
        stream_id,
        ended,
    }
}

#[tokio::test]
async fn a_large_message_waits_for_the_tunnel_and_arrives_whole() {
    let (link, mut wire) = link();
    let ctx = context(&link, 1);
    let mut channel = channel();
    let message = Inner::WsMessage {
        id: 1,
        text: Some("x".repeat(3 * TUNNEL_DATA_BYTES)),
        binary_b64: None,
    };
    let expected = chunk_count(message.to_bytes().len());

    let mut send = Box::pin(channel.send(&ctx, &message));
    assert!((&mut send).now_or_never().is_none(), "the sender must wait");
    assert!(link.out.queued_bytes() <= TUNNEL_DATA_BYTES);

    // A close passes although the data budget is full.
    link.send(&Frame::close(2, 4403, "revoked"));
    assert!(!link.out.has_overflowed());

    let mut data = 0;
    let mut streams = HashSet::new();
    loop {
        while let Some((bytes, _permit)) = wire.try_recv() {
            assert!(link.out.queued_bytes() <= TUNNEL_DATA_BYTES);
            let frame = Frame::decode(&bytes).unwrap();
            streams.insert((frame.stream_id, frame.kind == FrameType::Data));
            data += usize::from(frame.kind == FrameType::Data);
        }
        if let Some(sent) = (&mut send).now_or_never() {
            sent.unwrap();
            break;
        }
    }
    while let Some((bytes, _)) = wire.try_recv() {
        data += usize::from(Frame::decode(&bytes).unwrap().kind == FrameType::Data);
    }
    assert_eq!(data, expected);
    assert!(streams.contains(&(2, false)));
    assert_eq!(link.out.queued_bytes(), 0);
}

#[tokio::test]
async fn a_dead_tunnel_releases_waiting_senders() {
    let (link, wire) = link();
    let ctx = context(&link, 1);
    let mut channel = channel();
    let message = Inner::Pong {
        nonce: "x".repeat(3 * TUNNEL_DATA_BYTES),
    };
    let mut send = Box::pin(channel.send(&ctx, &message));
    assert!((&mut send).now_or_never().is_none());
    drop(wire);
    assert_eq!(send.now_or_never(), Some(Err(4500)));
    assert_eq!(link.out.queued_bytes(), 0);
}
