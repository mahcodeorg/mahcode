//! Cross-language Noise IK test vectors (design §4.6).
//!
//! The vectors are regenerated in memory and compared with the committed
//! fixture `tests/fixtures/noise_ik_vectors.json`, which the TypeScript
//! implementation (`frontend/src/relay/noise.test.ts`) reads directly.
//! Run with `MAHCODE_REGEN_VECTORS=1` to rewrite the fixture.
//!
//! Fixed key patterns (32 repeated bytes each):
//! - handshake `connect-empty-payloads`: initiator static `0x01`, initiator
//!   ephemeral `0x02`, responder static `0x03`, responder ephemeral `0x04`;
//! - handshake `pair-empty-payloads`: `0x11`, `0x12`, `0x13`, `0x14`.

use mahcode_server::relay_proto::ids::sha256_hex;
use mahcode_server::relay_proto::inner::{Inner, chunk_message};
use mahcode_server::relay_proto::noise::{
    Handshake, PROTOCOL, Purpose, fingerprint, prologue, public_key, sas,
};
use mahcode_server::relay_proto::pairing::gate_hash;
use serde_json::{Value, json};

enum From {
    Initiator,
    Responder,
}

fn handshake_vector(
    name: &str,
    machine_id: &str,
    purpose: Purpose,
    pattern: [u8; 4],
    messages: &[(From, Vec<u8>)],
) -> Value {
    let [is, ie, rs, re] = pattern.map(|byte| [byte; 32]);
    let prologue_bytes = prologue(machine_id, purpose);
    let mut initiator = Handshake::with_fixed_ephemeral_for_testing_only(
        &is,
        Some(&public_key(&rs)),
        &prologue_bytes,
        &ie,
    )
    .unwrap();
    let mut responder =
        Handshake::with_fixed_ephemeral_for_testing_only(&rs, None, &prologue_bytes, &re).unwrap();
    let msg1 = initiator.write().unwrap();
    responder.read(&msg1).unwrap();
    let msg2 = responder.write().unwrap();
    initiator.read(&msg2).unwrap();
    assert_eq!((msg1.len(), msg2.len()), (96, 48));
    let (mut i_t, i_h) = initiator.finish().unwrap();
    let (mut r_t, r_h) = responder.finish().unwrap();
    assert_eq!(i_h, r_h);
    let transport: Vec<Value> = messages
        .iter()
        .map(|(from, plaintext)| {
            let (sender, receiver, label) = match from {
                From::Initiator => (&mut i_t, &mut r_t, "initiator"),
                From::Responder => (&mut r_t, &mut i_t, "responder"),
            };
            let ciphertext = sender.encrypt(plaintext).unwrap();
            assert_eq!(&receiver.decrypt(&ciphertext).unwrap(), plaintext);
            json!({"from": label, "plaintext": hex::encode(plaintext), "ciphertext": hex::encode(&ciphertext)})
        })
        .collect();
    json!({
        "name": name,
        "prologue_utf8": String::from_utf8(prologue_bytes).unwrap(),
        "initiator_static_private": hex::encode(is),
        "initiator_static_public": hex::encode(public_key(&is)),
        "initiator_ephemeral_private": hex::encode(ie),
        "initiator_ephemeral_public": hex::encode(public_key(&ie)),
        "responder_static_private": hex::encode(rs),
        "responder_static_public": hex::encode(public_key(&rs)),
        "responder_ephemeral_private": hex::encode(re),
        "responder_ephemeral_public": hex::encode(public_key(&re)),
        "msg1": hex::encode(&msg1),
        "msg2": hex::encode(&msg2),
        "handshake_hash": hex::encode(i_h),
        "sas": sas(&i_h),
        "initiator_fingerprint": fingerprint(&public_key(&is)),
        "transport": transport,
    })
}

fn framed(message: &Inner) -> Vec<u8> {
    let mut chunks = chunk_message(&message.to_bytes());
    assert_eq!(chunks.len(), 1);
    chunks.remove(0)
}

fn chunk_vector(name: &str, len: usize) -> Value {
    let chunks = chunk_message(&vec![0x61; len]);
    json!({
        "name": name,
        "message_len": len,
        "message_byte": "61",
        "chunk_plaintext_lens": chunks.iter().map(Vec::len).collect::<Vec<_>>(),
        "chunk_flags": chunks.iter().map(|chunk| chunk[0]).collect::<Vec<_>>(),
    })
}

fn generate() -> Value {
    let connect = handshake_vector(
        "connect-empty-payloads",
        "00112233445566778899aabbccddeeff",
        Purpose::Connect,
        [0x01, 0x02, 0x03, 0x04],
        &[
            (From::Initiator, framed(&Inner::Ping { nonce: "n1".into() })),
            (
                From::Responder,
                framed(&Inner::Hello {
                    v: 1,
                    device_id: "0123456789abcdef".into(),
                    machine_name: "Home MacBook".into(),
                    daemon_version: "0.1.0".into(),
                }),
            ),
            (
                From::Initiator,
                framed(&Inner::HttpRequest {
                    id: 1,
                    method: "GET".into(),
                    path: "/api/v1/relay/status".into(),
                    headers: vec![("accept".into(), "application/json".into())],
                    body: None,
                    body_b64: None,
                }),
            ),
            (From::Responder, framed(&Inner::Pong { nonce: "n1".into() })),
            (From::Initiator, vec![0x00]),
        ],
    );
    let pair = handshake_vector(
        "pair-empty-payloads",
        "ffeeddccbbaa99887766554433221100",
        Purpose::Pair,
        [0x11, 0x12, 0x13, 0x14],
        &[
            (
                From::Initiator,
                framed(&Inner::PairRequest {
                    v: 1,
                    code: "0123456789abcdef".into(),
                    device_name: "Galaxy S24".into(),
                    platform: "android".into(),
                }),
            ),
            (
                From::Responder,
                framed(&Inner::PairStatus {
                    status: "waiting_approval".into(),
                }),
            ),
            (
                From::Responder,
                framed(&Inner::PairResult {
                    status: "rejected".into(),
                    device_id: None,
                    client_token: None,
                    machine_id: None,
                    machine_name: None,
                }),
            ),
        ],
    );
    let token = "q2Vh3l0bXl1nB2Xo5yjQd7c4mJ8kZpL1sT6wR9eA0uY";
    json!({
        "protocol": PROTOCOL,
        "version": 1,
        "handshakes": [connect, pair],
        "chunking": [
            chunk_vector("empty-message", 0),
            chunk_vector("one-full-chunk", 65_518),
            chunk_vector("two-chunk-message", 70_000),
            chunk_vector("two-full-chunks", 131_036),
        ],
        "derived": [
            {
                "name": "pair-gate",
                "machine_id": "00112233445566778899aabbccddeeff",
                "code": "0123456789abcdef",
                "gate_hash": gate_hash("00112233445566778899aabbccddeeff", "0123456789abcdef"),
            },
            {"name": "token-hash", "token": token, "token_hash": sha256_hex(token)},
        ],
    })
}

#[test]
fn noise_vectors_match_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/noise_ik_vectors.json");
    let generated = generate();
    let text = serde_json::to_string_pretty(&generated).unwrap() + "\n";
    if std::env::var_os("MAHCODE_REGEN_VECTORS").is_some_and(|value| value == "1") {
        std::fs::write(&path, text).unwrap();
        return;
    }
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(&path).expect("fixture missing; run with MAHCODE_REGEN_VECTORS=1"),
    )
    .unwrap();
    assert_eq!(
        committed, generated,
        "fixture is stale; run with MAHCODE_REGEN_VECTORS=1"
    );
}
