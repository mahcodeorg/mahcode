//! Tests for relay pairing link parsing, SAS formatting, and the pairing state machine.

#[path = "relay_support/mod.rs"]
mod relay_support;

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use mahcode_app::model::relay::proto::ids::b64url;
use mahcode_app::model::relay::proto::inner::Inner;
use mahcode_app::model::relay::proto::noise::{Purpose, fingerprint, public_key};
use mahcode_app::model::relay::proto::pairing::gate_hash;
use mahcode_app::model::relay::{
    LinkErrorReason, PairFailureKind, PairingEvent, PairingLink, format_sas, parse_pairing_link,
    sanitize_label, start_pairing,
};
use relay_support::{AcceptAction, FakeRelay, default_accept};

const PATIENCE: Duration = Duration::from_secs(5);
const NOW_MS: i64 = 1_794_484_800_000;
const MID: &str = "ffeeddccbbaa99887766554433221100";
const CODE: &str = "0123456789abcdef";

fn build_link(overrides: &[(&str, &str)]) -> String {
    let key = b64url(&[3u8; 32]);
    let exp = (NOW_MS / 1000 + 300).to_string();
    let defaults = [
        ("v", "1"),
        ("relay", "https://relay.example.com"),
        ("machine", MID),
        ("name", "Home MacBook"),
        ("key", key.as_str()),
        ("code", CODE),
        ("exp", exp.as_str()),
    ];
    let mut query = Vec::new();
    for (k, v) in defaults {
        let val = overrides
            .iter()
            .find(|(ok, _)| *ok == k)
            .map(|(_, ov)| *ov)
            .unwrap_or(v);
        query.push(format!(
            "{k}={}",
            url::form_urlencoded::byte_serialize(val.as_bytes()).collect::<String>()
        ));
    }
    format!("mahcode://pair?{}", query.join("&"))
}

fn link_for_relay(relay: &FakeRelay) -> PairingLink {
    let key = b64url(&relay.daemon_public);
    let now_s = mahcode_app::model::auth::now_ms() / 1000;
    let exp = (now_s + 300).to_string();
    let url = build_link(&[("relay", &relay.url), ("key", &key), ("exp", &exp)]);
    parse_pairing_link(&url, now_s * 1000).unwrap()
}

#[test]
fn parse_pairing_link_valid_and_localhost_http() {
    let key = b64url(&[3u8; 32]);
    let parsed = parse_pairing_link(&build_link(&[]), NOW_MS).unwrap();
    assert_eq!(
        parsed,
        PairingLink {
            relay_url: "https://relay.example.com".to_owned(),
            machine_id: MID.to_owned(),
            name: "Home MacBook".to_owned(),
            daemon_key: key,
            code: CODE.to_owned(),
            expires_at: (NOW_MS / 1000 + 300) * 1000,
        }
    );
    let local =
        parse_pairing_link(&build_link(&[("relay", "http://127.0.0.1:8080/")]), NOW_MS).unwrap();
    assert_eq!(local.relay_url, "http://127.0.0.1:8080");
    assert_eq!(format_sas("123456"), "123 456");

    let dbg = format!("{parsed:?}");
    assert!(!dbg.contains(CODE));
    assert!(dbg.contains("<redacted>"));
}

#[test]
fn parse_pairing_link_rejects_bad_inputs() {
    let expired = (NOW_MS / 1000 - 400).to_string();
    assert_eq!(
        parse_pairing_link(&build_link(&[("v", "2")]), NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Version
    );
    assert_eq!(
        parse_pairing_link(&build_link(&[("exp", &expired)]), NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Expired
    );
    assert_eq!(
        parse_pairing_link(&build_link(&[("relay", "http://relay.example")]), NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Invalid
    );
    assert_eq!(
        parse_pairing_link(&build_link(&[("machine", "xyz")]), NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Invalid
    );
    assert_eq!(
        parse_pairing_link(&build_link(&[("key", "AAAA")]), NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Invalid
    );
    assert_eq!(
        parse_pairing_link(&build_link(&[("code", "0123456789abcdei")]), NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Invalid
    );
    assert_eq!(
        parse_pairing_link("https://example.com/pair?v=1", NOW_MS)
            .unwrap_err()
            .reason,
        LinkErrorReason::Invalid
    );
}

#[test]
fn sanitize_label_and_gate_hash() {
    assert_eq!(
        sanitize_label("\u{1b}[31mEvil\u{202e} Mac\u{0007}", 64),
        "Evil Mac"
    );
    assert_eq!(
        parse_pairing_link(&build_link(&[("name", "")]), NOW_MS)
            .unwrap()
            .name,
        "mahcode machine"
    );
    assert_eq!(
        gate_hash("00112233445566778899aabbccddeeff", "0123456789abcdef"),
        "46db9afb6ea17216f701c5c945c5b0038441201c6d01c339ebc2cf87ea72b248"
    );
}

#[test]
fn pairing_approved_matches_sas_and_returns_credentials() {
    let seen_sas = Arc::new(Mutex::new(String::new()));
    let seen_sas_c = Arc::clone(&seen_sas);
    let relay = FakeRelay::start(
        Purpose::Pair,
        MID,
        Arc::new(|path, protocols| {
            assert_eq!(path, format!("/v1/pair/{MID}"));
            assert!(protocols.contains(&"mahcode-relay.v1".to_owned()));
            assert!(protocols.contains(&format!("mahcode-relay.pair.{}", gate_hash(MID, CODE))));
            AcceptAction::Proceed
        }),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::PairRequest { v, code, .. } = msg {
                assert_eq!(v, 1);
                assert_eq!(code, CODE);
                *seen_sas_c.lock().unwrap() = peer.sas();
                let _ = peer.send(&Inner::PairStatus {
                    status: "waiting_approval".into(),
                });
                let _ = peer.send(&Inner::PairResult {
                    status: "approved".into(),
                    device_id: Some("dev-123".into()),
                    client_token: Some("tok-123".into()),
                    machine_id: Some(MID.into()),
                    machine_name: Some("Home MacBook".into()),
                });
            }
        }),
    );

    let (tx, rx) = mpsc::channel();
    let _handle = start_pairing(
        link_for_relay(&relay),
        "Desktop".into(),
        "macos".into(),
        None,
        move |ev| {
            let _ = tx.send(ev);
        },
    );

    let (got_sas, got_fp) = match rx.recv_timeout(PATIENCE).unwrap() {
        PairingEvent::WaitingApproval { sas, fingerprint } => (sas, fingerprint),
        other => panic!("expected WaitingApproval, got {other:?}"),
    };
    assert_eq!(got_sas, *seen_sas.lock().unwrap());

    let res = match rx.recv_timeout(PATIENCE).unwrap() {
        PairingEvent::Done(Ok(res)) => res,
        other => panic!("expected Done(Ok), got {other:?}"),
    };
    assert_eq!(res.machine_name, "Home MacBook");
    assert_eq!(res.relay.machine_id, MID);
    assert_eq!(res.relay.device_id, "dev-123");
    assert_eq!(res.secrets.client_token, "tok-123");
    let priv_bytes = res.secrets.device_private_key_bytes().unwrap();
    assert_eq!(fingerprint(&public_key(&priv_bytes)), got_fp);
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn pairing_status_failures_and_wrong_machine_id() {
    let cases = [
        ("rejected", PairFailureKind::Rejected),
        ("bad_code", PairFailureKind::BadCode),
        ("busy", PairFailureKind::Busy),
        ("weird", PairFailureKind::Error),
    ];
    for (status, expected) in cases {
        let status = status.to_owned();
        let relay = FakeRelay::start(
            Purpose::Pair,
            MID,
            default_accept(),
            None,
            Arc::new(move |msg, peer| {
                if let Inner::PairRequest { .. } = msg {
                    let _ = peer.send(&Inner::PairResult {
                        status: status.clone(),
                        device_id: None,
                        client_token: None,
                        machine_id: None,
                        machine_name: None,
                    });
                }
            }),
        );
        let (tx, rx) = mpsc::channel();
        let _h = start_pairing(
            link_for_relay(&relay),
            "App".into(),
            "macos".into(),
            None,
            move |ev| {
                let _ = tx.send(ev);
            },
        );
        match rx.recv_timeout(PATIENCE).unwrap() {
            PairingEvent::Done(Err(err)) => assert_eq!(err.kind, expected),
            other => panic!("expected Done(Err({expected:?})), got {other:?}"),
        }
    }

    let relay = FakeRelay::start(
        Purpose::Pair,
        MID,
        default_accept(),
        None,
        Arc::new(|msg, peer| {
            if let Inner::PairRequest { .. } = msg {
                let _ = peer.send(&Inner::PairResult {
                    status: "approved".into(),
                    device_id: Some("d".into()),
                    client_token: Some("t".into()),
                    machine_id: Some("0".repeat(32)),
                    machine_name: None,
                });
            }
        }),
    );
    let (tx, rx) = mpsc::channel();
    let _h = start_pairing(
        link_for_relay(&relay),
        "App".into(),
        "macos".into(),
        None,
        move |ev| {
            let _ = tx.send(ev);
        },
    );
    match rx.recv_timeout(PATIENCE).unwrap() {
        PairingEvent::Done(Err(err)) => assert_eq!(err.kind, PairFailureKind::Error),
        other => panic!("expected wrong machine id error, got {other:?}"),
    }
}

#[test]
fn pairing_close_codes_expired_throttled_offline() {
    let cases = [
        (4408, "", PairFailureKind::Expired, None),
        (
            4429,
            "retry_after=120",
            PairFailureKind::Throttled,
            Some("retry in 2 min"),
        ),
        (4503, "machine_offline", PairFailureKind::Offline, None),
    ];
    for (code, reason, expected, needle) in cases {
        let reason = reason.to_owned();
        let relay = FakeRelay::start(
            Purpose::Pair,
            MID,
            Arc::new(move |_, _| AcceptAction::Close(code, reason.clone())),
            None,
            Arc::new(|_, _| {}),
        );
        let (tx, rx) = mpsc::channel();
        let _h = start_pairing(
            link_for_relay(&relay),
            "App".into(),
            "macos".into(),
            None,
            move |ev| {
                let _ = tx.send(ev);
            },
        );
        match rx.recv_timeout(PATIENCE).unwrap() {
            PairingEvent::Done(Err(err)) => {
                assert_eq!(err.kind, expected);
                if let Some(sub) = needle {
                    assert!(err.message.contains(sub), "got: {}", err.message);
                }
            }
            other => panic!("expected close {code} -> {expected:?}, got {other:?}"),
        }
    }
}

#[test]
fn pairing_cancel_while_waiting_emits_no_done() {
    let relay = FakeRelay::start(
        Purpose::Pair,
        MID,
        default_accept(),
        None,
        Arc::new(|msg, peer| {
            if let Inner::PairRequest { .. } = msg {
                let _ = peer.send(&Inner::PairStatus {
                    status: "waiting_approval".into(),
                });
            }
        }),
    );
    let (tx, rx) = mpsc::channel();
    let handle = start_pairing(
        link_for_relay(&relay),
        "App".into(),
        "macos".into(),
        None,
        move |ev| {
            let _ = tx.send(ev);
        },
    );
    assert!(matches!(
        rx.recv_timeout(PATIENCE).unwrap(),
        PairingEvent::WaitingApproval { .. }
    ));
    handle.cancel();
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}
