use futures_util::FutureExt;

use super::{Closed, channel};

#[test]
fn a_waiting_send_holds_back_until_the_written_item_is_released() {
    let (tx, mut rx) = channel::<u8>(10, 10);
    tx.send(1, 6).now_or_never().unwrap().unwrap();
    let (item, permit) = rx.try_recv().unwrap();
    assert_eq!((item, tx.queued_bytes()), (1, 6), "in flight still counts");
    let mut second = Box::pin(tx.send(2, 6));
    assert!((&mut second).now_or_never().is_none());
    drop(permit);
    second.now_or_never().unwrap().unwrap();
    assert_eq!(tx.queued_bytes(), 6);
}

#[test]
fn control_items_pass_while_the_data_budget_is_full() {
    let (tx, mut rx) = channel::<u8>(4, 4);
    tx.try_send(1, 4).unwrap();
    tx.control(2, 4).unwrap();
    assert!(!tx.has_overflowed());
    assert_eq!(rx.try_recv().unwrap().0, 1, "order is kept");
    assert_eq!(rx.try_recv().unwrap().0, 2);
}

#[test]
fn control_items_are_bounded_too() {
    let (tx, _rx) = channel::<u8>(100, 4);
    let held = tx.control(1, 4);
    assert!(held.is_ok());
    assert_eq!(tx.control(2, 1), Err(Closed));
    assert!(tx.has_overflowed());
}

#[test]
fn abort_frees_the_queue_and_delivers_only_the_last_item() {
    let (tx, mut rx) = channel::<u8>(8, 8);
    tx.try_send(1, 4).unwrap();
    tx.try_send(2, 4).unwrap();
    let waiting = tx.send(3, 4);
    tx.abort(Some(9));
    assert_eq!(tx.queued_bytes(), 0);
    assert_eq!(waiting.now_or_never(), Some(Err(Closed)));
    assert_eq!(rx.recv().now_or_never().unwrap().unwrap().0, 9);
    assert!(rx.recv().now_or_never().unwrap().is_none());
}

#[test]
fn finish_keeps_what_is_queued_and_refuses_more() {
    let (tx, mut rx) = channel::<u8>(8, 8);
    tx.try_send(1, 8).unwrap();
    tx.finish(2);
    assert_eq!(tx.try_send(3, 1), Err(Closed));
    assert_eq!(rx.try_recv().unwrap().0, 1);
    assert_eq!(rx.try_recv().unwrap().0, 2);
}

#[test]
fn dropping_the_receiver_releases_waiting_senders_and_queued_bytes() {
    let (tx, rx) = channel::<u8>(4, 4);
    tx.try_send(1, 4).unwrap();
    let waiting = tx.send(2, 4);
    drop(rx);
    assert_eq!(waiting.now_or_never(), Some(Err(Closed)));
    assert_eq!(tx.queued_bytes(), 0);
}

#[test]
fn the_receiver_drains_then_ends_when_every_sender_is_gone() {
    let (tx, mut rx) = channel::<u8>(8, 8);
    let clone = tx.clone();
    tx.try_send(1, 1).unwrap();
    drop(tx);
    assert!(rx.recv().now_or_never().is_some());
    assert!(rx.recv().now_or_never().is_none(), "a sender remains");
    drop(clone);
    assert!(rx.recv().now_or_never().unwrap().is_none());
}
