use super::control::Control;
use super::frame::{Frame, FrameError, FrameType, OpenPayload};
use super::ids;
use super::inner::{CHUNK_LEN, ChunkError, Inner, Reassembler, chunk_message};
use super::noise::{Handshake, Purpose, fingerprint, prologue, public_key, sas};
use super::pairing::{PLATFORMS, PairLink, gate_hash, sanitize_device_name};

#[test]
fn frame_round_trip_and_errors() {
    let frame = Frame::data(7, vec![1, 2, 3]);
    assert_eq!(Frame::decode(&frame.encode()).unwrap(), frame);
    assert_eq!(Frame::decode(&[0, 0, 0, 1]), Err(FrameError::Short));
    let too_big = Frame::new(1, FrameType::Open, vec![0; 16_385]).encode();
    assert_eq!(Frame::decode(&too_big), Err(FrameError::TooLarge));
    let unknown = Frame::decode(&[0, 0, 0, 1, 9]).unwrap();
    assert_eq!(unknown.kind, FrameType::Unknown(9));
}

#[test]
fn close_frame_truncates_reason() {
    let close = Frame::close(3, 4403, &"é".repeat(100));
    let (code, reason) = close.close_parts();
    assert_eq!(code, 4403);
    assert!(reason.len() <= 123);
}

#[test]
fn open_payload_json_shape() {
    let open = OpenPayload::Connect {
        token_id: "aa".into(),
        client_ip: "1.2.3.4".into(),
    };
    let json: serde_json::Value = serde_json::to_value(&open).unwrap();
    assert_eq!(json["kind"], "connect");
    assert_eq!(json["token_id"], "aa");
}

#[test]
fn control_json_shape_and_unknown() {
    let msg = Control::OpenPairing {
        req: 4,
        pairing_id: "p".into(),
        gate_hash: "g".into(),
        expires_at: 10,
    };
    let json = serde_json::to_value(&msg).unwrap();
    assert_eq!(json["t"], "open_pairing");
    let ack: Control = serde_json::from_str(r#"{"t":"ack","req":4,"ok":true}"#).unwrap();
    assert_eq!(ack.req(), Some(4));
    let unknown: Control = serde_json::from_str(r#"{"t":"future","x":1}"#).unwrap();
    assert_eq!(unknown, Control::Unknown);
}

#[test]
fn ids_have_expected_shapes() {
    assert!(ids::is_hex_id(&ids::new_machine_id(), 32));
    assert!(ids::is_hex_id(&ids::new_short_id(), 16));
    assert_eq!(ids::new_secret().len(), 43);
    let code = ids::new_pairing_code();
    assert!(ids::is_pairing_code(&code), "{code}");
    assert!(!ids::is_pairing_code("0123456789abcdei"));
}

#[test]
fn chunking_round_trip() {
    let message = vec![b'a'; 70_000];
    let chunks = chunk_message(&message);
    assert_eq!(
        chunks.iter().map(Vec::len).collect::<Vec<_>>(),
        vec![65_519, 4_483]
    );
    let mut reassembler = Reassembler::default();
    assert_eq!(reassembler.push(&chunks[0]).unwrap(), None);
    assert_eq!(reassembler.push(&chunks[1]).unwrap(), Some(message));
    assert_eq!(chunk_message(&[0; CHUNK_LEN]).len(), 1);
    assert_eq!(chunk_message(&[]), vec![vec![0]]);
    assert_eq!(reassembler.push(&[2, b'x']), Err(ChunkError::Bad));
    assert_eq!(reassembler.push(&[]), Err(ChunkError::Bad));
}

#[test]
fn inner_messages_serialize_per_spec() {
    let msg = Inner::HttpRequest {
        id: 1,
        method: "GET".into(),
        path: "/api/v1/sessions".into(),
        headers: vec![("accept".into(), "application/json".into())],
        body: None,
        body_b64: None,
    };
    let json = serde_json::to_value(&msg).unwrap();
    assert_eq!(json["headers"][0][0], "accept");
    assert!(json.get("body").is_none());
    let opened = serde_json::to_value(Inner::WsOpened {
        id: 2,
        protocol: None,
    })
    .unwrap();
    assert!(opened["protocol"].is_null());
    let reserved: Inner = serde_json::from_str(r#"{"t":"pair_forward","id":1}"#).unwrap();
    assert_eq!(reserved, Inner::Unknown);
}

#[test]
fn noise_handshake_and_transport() {
    let client = [1_u8; 32];
    let daemon = [3_u8; 32];
    let prologue = prologue("00112233445566778899aabbccddeeff", Purpose::Connect);
    let mut initiator = Handshake::initiator(&client, &public_key(&daemon), &prologue).unwrap();
    let mut responder = Handshake::responder(&daemon, &prologue).unwrap();
    let msg1 = initiator.write().unwrap();
    assert_eq!(msg1.len(), 96);
    responder.read(&msg1).unwrap();
    assert_eq!(responder.remote_static(), Some(public_key(&client)));
    let msg2 = responder.write().unwrap();
    assert_eq!(msg2.len(), 48);
    initiator.read(&msg2).unwrap();
    let (mut i_t, i_h) = initiator.finish().unwrap();
    let (mut r_t, r_h) = responder.finish().unwrap();
    assert_eq!(i_h, r_h);
    assert_eq!(sas(&i_h).len(), 6);
    let ct = i_t.encrypt(b"\x00hello").unwrap();
    assert_eq!(r_t.decrypt(&ct).unwrap(), b"\x00hello");
    let back = r_t.encrypt(b"x").unwrap();
    assert!(r_t.decrypt(&back).is_err());
}

#[test]
fn prologue_mismatch_fails() {
    let client = [1_u8; 32];
    let daemon = [3_u8; 32];
    let mid = "00112233445566778899aabbccddeeff";
    let mut initiator =
        Handshake::initiator(&client, &public_key(&daemon), &prologue(mid, Purpose::Pair)).unwrap();
    let mut responder = Handshake::responder(&daemon, &prologue(mid, Purpose::Connect)).unwrap();
    assert!(responder.read(&initiator.write().unwrap()).is_err());
}

#[test]
fn fingerprint_shape() {
    let fp = fingerprint(&public_key(&[1; 32]));
    assert_eq!(fp.len(), 14);
    assert_eq!(fp.as_bytes()[4], b'-');
    assert_eq!(fp, fp.to_uppercase());
}

#[test]
fn pair_link_round_trip() {
    let link = PairLink {
        relay: "https://relay.example".into(),
        machine: "00112233445566778899aabbccddeeff".into(),
        name: "Home Mac & co".into(),
        key: "abc_-".into(),
        code: "0123456789abcdef".into(),
        exp: 1_700_000_000,
    };
    let text = link.to_link();
    assert!(text.contains("name=Home%20Mac%20%26%20co"), "{text}");
    assert_eq!(PairLink::parse(&text), Some(link));
    assert_eq!(
        PairLink::parse("mahcode://pair?v=2&relay=x&machine=y"),
        None
    );
}

#[test]
fn gate_hash_is_sha256_hex() {
    let hash = gate_hash("00112233445566778899aabbccddeeff", "0123456789abcdef");
    assert_eq!(hash.len(), 64);
}

#[test]
fn sanitize_strips_dangerous_characters() {
    assert_eq!(
        sanitize_device_name("\u{1b}[31mPhone\u{1b}[0m\u{202e}x\n"),
        "Phonex"
    );
    assert_eq!(sanitize_device_name("   "), "Unnamed device");
    assert_eq!(sanitize_device_name(&"a".repeat(100)).len(), 64);
}

#[test]
fn pairing_accepts_every_client_platform() {
    for platform in ["android", "ios", "web", "macos", "tui", "cli"] {
        assert!(PLATFORMS.contains(&platform), "{platform} must be able to pair");
    }
}
