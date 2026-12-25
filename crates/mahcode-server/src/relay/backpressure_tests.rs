use std::time::Duration;

use super::hub::{Hub, StreamEvent, TunnelOut};
use super::limits::QueueLimits;
use crate::relay_proto::frame::{Frame, FrameType};

const KIB: usize = 1024;

fn limits() -> QueueLimits {
    QueueLimits {
        stream_bytes: 64 * KIB,
        machine_bytes: 128 * KIB,
        total_bytes: 192 * KIB,
        tunnel_bytes: 8 * KIB,
        control_bytes: 8 * KIB,
        write_stall: Duration::from_secs(60),
    }
}

fn data() -> StreamEvent {
    StreamEvent::Data(vec![7; 8 * KIB])
}

fn frames(rx: &mut super::hub::TunnelReceiver) -> Vec<Frame> {
    std::iter::from_fn(|| rx.try_recv())
        .filter_map(|(out, _)| match out {
            TunnelOut::Frame(bytes) => Frame::decode(&bytes).ok(),
            TunnelOut::Close(..) => None,
        })
        .collect()
}

#[test]
fn a_stalled_stream_is_closed_at_its_limit_and_others_keep_receiving() {
    let hub = Hub::with_limits(limits());
    let (generation, _tx, mut tunnel) = hub.attach_tunnel("m");
    let (stalled, mut stalled_rx) = hub.open_connect("m", "t", "ip").unwrap();
    let (healthy, mut healthy_rx) = hub.open_connect("m", "t", "ip").unwrap();

    for _ in 0..50 {
        hub.daemon_frame("m", generation, stalled.stream_id, data());
        hub.daemon_frame("m", generation, healthy.stream_id, data());
        assert!(matches!(healthy_rx.try_recv(), Some(StreamEvent::Data(_))));
        assert!(hub.queued_bytes() <= limits().stream_bytes);
    }

    assert_eq!(hub.stream_count("m"), 1, "only the stalled stream left");
    assert_eq!(hub.queued_bytes(), 0, "its queue was freed at once");
    assert!(matches!(
        stalled_rx.try_recv(),
        Some(StreamEvent::Close(1001, reason)) if reason == "client_too_slow"
    ));
    let closes: Vec<u32> = frames(&mut tunnel)
        .iter()
        .filter(|frame| frame.kind == FrameType::Close)
        .map(|frame| frame.stream_id)
        .collect();
    assert_eq!(closes, [stalled.stream_id], "the daemon is told once");
}

#[test]
fn machine_and_relay_totals_close_the_fullest_stream() {
    let hub = Hub::with_limits(limits());
    let (first, _tx1, _rx1) = hub.attach_tunnel("a");
    let (second, _tx2, _rx2) = hub.attach_tunnel("b");
    let mut held = Vec::new();
    for _ in 0..3 {
        held.push(hub.open_connect("a", "t", "ip").unwrap());
    }
    for (handle, _) in &held {
        for _ in 0..7 {
            hub.daemon_frame("a", first, handle.stream_id, data());
        }
    }
    assert!(hub.queued_bytes() <= limits().machine_bytes);
    assert_eq!(hub.stream_count("a"), 2);

    for _ in 0..3 {
        held.push(hub.open_connect("b", "t", "ip").unwrap());
    }
    for (handle, _) in &held[3..] {
        for _ in 0..7 {
            hub.daemon_frame("b", second, handle.stream_id, data());
        }
    }
    assert!(hub.queued_bytes() <= limits().total_bytes);

    drop(held);
    hub.detach_tunnel("a", first);
    hub.detach_tunnel("b", second);
    assert_eq!(hub.queued_bytes(), 0);
}

#[test]
fn revocation_and_close_get_through_a_full_stream() {
    let hub = Hub::with_limits(limits());
    let (generation, _tx, _tunnel) = hub.attach_tunnel("m");
    let (revoked, mut revoked_rx) = hub.open_connect("m", "t", "ip").unwrap();
    let (refused, mut refused_rx) = hub.open_connect("m", "u", "ip").unwrap();
    for _ in 0..7 {
        hub.daemon_frame("m", generation, revoked.stream_id, data());
        hub.daemon_frame("m", generation, refused.stream_id, data());
    }

    hub.close_token_streams("m", "t");
    assert!(matches!(
        revoked_rx.try_recv(),
        Some(StreamEvent::Close(4401, _))
    ));
    let close = StreamEvent::Close(4403, "revoked".into());
    hub.daemon_frame("m", generation, refused.stream_id, close);
    assert!(matches!(
        refused_rx.try_recv(),
        Some(StreamEvent::Close(4403, _))
    ));
    assert_eq!((hub.stream_count("m"), hub.queued_bytes()), (0, 0));
}

#[test]
fn a_normal_close_follows_the_queued_data() {
    let hub = Hub::with_limits(limits());
    let (generation, _tx, _tunnel) = hub.attach_tunnel("m");
    let (handle, mut rx) = hub.open_connect("m", "t", "ip").unwrap();
    for _ in 0..7 {
        hub.daemon_frame("m", generation, handle.stream_id, data());
    }
    let close = StreamEvent::Close(1000, "approved".into());
    hub.daemon_frame("m", generation, handle.stream_id, close);

    for _ in 0..7 {
        assert!(matches!(rx.try_recv(), Some(StreamEvent::Data(_))));
    }
    assert!(matches!(rx.try_recv(), Some(StreamEvent::Close(1000, _))));
    assert_eq!(hub.queued_bytes(), 0);
}

#[tokio::test]
async fn client_data_waits_for_the_tunnel_while_control_frames_pass() {
    use futures_util::FutureExt;

    let hub = Hub::with_limits(limits());
    let (_generation, _tx, mut tunnel) = hub.attach_tunnel("m");
    let (handle, _rx) = hub.open_connect("m", "t", "ip").unwrap();
    hub.client_data(&handle, vec![1; 6 * KIB]).await;
    let mut blocked = Box::pin(hub.client_data(&handle, vec![2; 6 * KIB]));
    assert!((&mut blocked).now_or_never().is_none(), "must wait");

    hub.close_token_streams("m", "t");
    let kinds: Vec<FrameType> = frames(&mut tunnel).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [FrameType::Open, FrameType::Data, FrameType::Close]);
    assert!(blocked.now_or_never().is_some(), "room again");
}

#[test]
fn a_daemon_that_reads_nothing_overflows_its_control_frames() {
    let hub = Hub::with_limits(limits());
    let (_generation, tx, _tunnel) = hub.attach_tunnel("m");
    for _ in 0..200 {
        hub.send_control("m", &Frame::close(1, 1000, "x"));
    }
    assert!(tx.has_overflowed());
    assert!(tx.queued_items() <= limits().control_bytes / 128);
}
