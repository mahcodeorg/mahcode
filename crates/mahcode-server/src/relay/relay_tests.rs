use super::config::validate_enroll_token;
use super::db::RelayDb;
use super::hub::{Hub, StreamEvent, TunnelOut};
use crate::relay_proto::frame::{Frame, FrameType};

#[test]
fn enroll_token_must_be_long() {
    assert!(validate_enroll_token("short").is_err());
    assert_eq!(
        validate_enroll_token(&format!(" {} \n", "x".repeat(32))).unwrap(),
        "x".repeat(32)
    );
}

#[test]
fn db_tokens_cascade_with_machine() {
    let db = RelayDb::open_in_memory().unwrap();
    db.insert_machine("m", "Mac", "h").unwrap();
    db.add_token("m", "t1", "hash1", "phone").unwrap();
    assert!(db.add_token("m", "t1", "hash2", "dup").is_err());
    assert_eq!(
        db.lookup_token("hash1").unwrap(),
        Some(("m".into(), "t1".into()))
    );
    assert_eq!(db.list_tokens("m").unwrap().len(), 1);
    db.delete_machine("m").unwrap();
    assert_eq!(db.lookup_token("hash1").unwrap(), None);
}

#[test]
fn hub_replaces_tunnel_and_closes_streams() {
    let hub = Hub::default();
    let (_g1, _tx1, mut old_rx) = hub.attach_tunnel("m");
    let (_handle, mut stream_rx) = hub.open_connect("m", "t", "1.2.3.4").unwrap();
    let open = match old_rx.try_recv().unwrap().0 {
        TunnelOut::Frame(bytes) => Frame::decode(&bytes).unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!((open.stream_id, open.kind), (1, FrameType::Open));
    let (_g2, _tx2, _new_rx) = hub.attach_tunnel("m");
    assert!(matches!(
        stream_rx.try_recv().unwrap(),
        StreamEvent::Close(4503, _)
    ));
    assert!(matches!(
        old_rx.try_recv().unwrap().0,
        TunnelOut::Close(4409, _)
    ));
}

#[test]
fn hub_pair_requires_open_window_and_limits_attempts() {
    let hub = Hub::default();
    let (_g, _tx, _rx) = hub.attach_tunnel("m");
    let gate = "a".repeat(64);
    assert_eq!(hub.open_pair("m", &gate, "ip").err(), Some(4408));
    let expires = crate::relay_proto::ids::unix_now() + 60;
    assert!(hub.open_pairing("m", "0011223344556677", &gate, expires));
    for _ in 0..3 {
        assert!(hub.open_pair("m", &gate, "ip").is_ok());
    }
    assert_eq!(hub.open_pair("m", &gate, "ip").err(), Some(4408));
}

#[test]
fn hub_offline_machine_is_4503() {
    let hub = Hub::default();
    assert_eq!(hub.open_connect("m", "t", "ip").err(), Some(4503));
}
