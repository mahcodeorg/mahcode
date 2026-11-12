use serde_json::json;

use super::{dial_host, select_device};
use crate::relay_pair::{check_interactive, normalize_sas, render_qr};

#[test]
fn wildcard_hosts_dial_loopback() {
    assert_eq!(dial_host("0.0.0.0"), "127.0.0.1");
    assert_eq!(dial_host("::"), "[::1]");
    assert_eq!(dial_host("::1"), "[::1]");
    assert_eq!(dial_host("127.0.0.1"), "127.0.0.1");
}

#[test]
fn device_selection_by_id_or_unique_prefix() {
    let devices = vec![
        json!({"id": "aaaa000000000000", "name": "Galaxy S24"}),
        json!({"id": "bbbb000000000000", "name": "Galaxy Tab"}),
        json!({"id": "cccc000000000000", "name": "Pixel"}),
    ];
    assert_eq!(
        select_device(&devices, "bbbb000000000000").unwrap()["name"],
        "Galaxy Tab"
    );
    assert_eq!(
        select_device(&devices, "pix").unwrap()["id"],
        "cccc000000000000"
    );
    assert!(select_device(&devices, "galaxy").is_err());
    assert!(select_device(&devices, "iphone").is_err());
}

#[test]
fn pairing_requires_a_human_terminal() {
    assert!(check_interactive(true, true).is_err());
    assert!(check_interactive(false, false).is_err());
    assert!(check_interactive(false, true).is_ok());
}

#[test]
fn sas_input_is_normalized() {
    assert_eq!(normalize_sas(" 123 456\n"), "123456");
    assert_eq!(normalize_sas("\n"), "");
}

#[test]
fn qr_renders_with_half_blocks() {
    let qr = render_qr("mahcode://pair?v=1&relay=https%3A%2F%2Frelay.example").unwrap();
    assert!(qr.lines().count() > 10);
    assert!(qr.contains('█') || qr.contains('▀') || qr.contains('▄'));
}
