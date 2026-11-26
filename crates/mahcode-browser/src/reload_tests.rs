//! Tests for extension reload control-frame plumbing, reconnection wait,
//! capability detection, and CLI report formatting.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{DuplexStream, duplex};

use super::bridge::BrowserBridge;
use super::host::{run_host_with_identity, socket_path};
use super::process_info::ParentBrowserInfo;
use super::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};
use super::reload::{ReloadOutcome, ReloadStatus, format_reload_report, reload_all};

async fn spawn_host(
    dir: &std::path::Path,
    pid: u32,
    browser_pid: Option<u32>,
) -> (DuplexStream, DuplexStream, tokio::task::JoinHandle<()>) {
    let (ext_out, host_in) = duplex(1 << 16);
    let (host_out, ext_in) = duplex(1 << 16);
    let sock_dir = dir.to_owned();
    let parent = ParentBrowserInfo { browser_pid, user_data_dir: None };
    let task = tokio::spawn(async move {
        let _ = run_host_with_identity(host_in, host_out, &sock_dir, pid, parent, Arc::new(|_| {}))
            .await;
    });
    let socket = socket_path(dir, pid);
    for _ in 0..100 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (ext_out, ext_in, task)
}

async fn send(ext_out: &mut DuplexStream, value: Value) {
    write_frame(ext_out, value.to_string().as_bytes()).await.unwrap();
}

async fn recv(ext_in: &mut DuplexStream) -> Value {
    let frame = read_frame(ext_in, MAX_FROM_EXTENSION).await.unwrap().unwrap();
    serde_json::from_slice(&frame).unwrap()
}

#[tokio::test]
async fn reload_control_message_reaches_extension_and_waits_for_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let (mut old_out, mut old_in, old_host) = spawn_host(dir.path(), 60001, Some(33509)).await;
    send(
        &mut old_out,
        json!({
            "type": "hello",
            "name": "Google Chrome",
            "version": "157.0.0.0",
            "extension_version": "0.2.12",
            "capabilities": ["reload"]
        }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(30)).await;

    let sock_dir = dir.path().to_owned();
    let ext_sim = tokio::spawn(async move {
        let req = recv(&mut old_in).await;
        assert_eq!(req["type"], "reload");
        send(&mut old_out, json!({"id": req["id"], "ack": true})).await;
        // Flush, close old native port (host exits), then connect a fresh host with the new version.
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(old_out);
        drop(old_in);
        let _ = old_host.await;

        let (mut new_out, _new_in, new_host) = spawn_host(&sock_dir, 60002, Some(33509)).await;
        send(
            &mut new_out,
            json!({
                "type": "hello",
                "name": "Google Chrome",
                "version": "157.0.0.0",
                "extension_version": "0.2.13",
                "capabilities": ["reload"]
            }),
        )
        .await;
        // Keep new host alive until test finishes.
        tokio::time::sleep(Duration::from_secs(2)).await;
        drop(new_out);
        let _ = new_host.await;
    });

    let bridge = BrowserBridge::new(dir.path().to_owned());
    let outcomes = reload_all(&bridge, Duration::from_secs(3), Duration::from_millis(25)).await;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].before_version, "0.2.12");
    assert_eq!(
        outcomes[0].status,
        ReloadStatus::Reloaded { after_version: "0.2.13".into(), new_pid: 60002 }
    );
    let report = format_reload_report(&outcomes).join("\n");
    assert!(report.contains("0.2.12 → 0.2.13"), "{report}");
    assert!(report.contains("60001 → 60002"), "{report}");
    ext_sim.abort();
}

#[tokio::test]
async fn reload_reports_unsupported_for_legacy_extension_without_capability() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ext_out, mut ext_in, _host) = spawn_host(dir.path(), 60011, Some(33509)).await;
    send(
        &mut ext_out,
        json!({
            "type": "hello",
            "name": "Google Chrome",
            "version": "157.0.0.0",
            "extension_version": "0.2.11"
        }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(30)).await;

    let bridge = BrowserBridge::new(dir.path().to_owned());
    let outcomes = reload_all(&bridge, Duration::from_millis(200), Duration::from_millis(25)).await;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].before_version, "0.2.11");
    assert_eq!(outcomes[0].status, ReloadStatus::Unsupported);

    // Confirm no reload control frame was sent to the legacy extension.
    assert!(
        tokio::time::timeout(
            Duration::from_millis(50),
            read_frame(&mut ext_in, MAX_FROM_EXTENSION)
        )
        .await
        .is_err()
    );
    let report = format_reload_report(&outcomes).join("\n");
    assert!(report.contains("0.2.11"), "{report}");
    assert!(report.contains("does not support automatic reload"), "{report}");
    assert!(report.contains("chrome://extensions"), "{report}");
}

#[tokio::test]
async fn reload_reports_not_reconnected_when_extension_does_not_return() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ext_out, mut ext_in, host) = spawn_host(dir.path(), 60021, Some(44001)).await;
    send(
        &mut ext_out,
        json!({
            "type": "hello",
            "name": "Google Chrome",
            "version": "157.0.0.0",
            "extension_version": "0.2.12",
            "capabilities": ["reload"]
        }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(30)).await;

    let ext_sim = tokio::spawn(async move {
        let req = recv(&mut ext_in).await;
        assert_eq!(req["type"], "reload");
        send(&mut ext_out, json!({"id": req["id"], "ack": true})).await;
        tokio::time::sleep(Duration::from_millis(15)).await;
        drop(ext_out);
        drop(ext_in);
        let _ = host.await;
    });

    let bridge = BrowserBridge::new(dir.path().to_owned());
    let outcomes = reload_all(&bridge, Duration::from_millis(150), Duration::from_millis(25)).await;
    ext_sim.await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(outcomes[0].status, ReloadStatus::NotReconnected { .. }));
    let report = format_reload_report(&outcomes).join("\n");
    assert!(report.contains("did not reconnect"), "{report}");
    assert!(report.contains("chrome://extensions"), "{report}");
    assert!(report.contains("permission"), "{report}");
}

#[test]
fn format_reload_report_covers_empty_and_failed_states() {
    let empty = format_reload_report(&[]).join("\n");
    assert!(empty.contains("No browser is connected"), "{empty}");

    let failed = format_reload_report(&[ReloadOutcome {
        name: "Brave".into(),
        version: "157".into(),
        browser_pid: Some(99),
        user_data_dir: None,
        old_pid: 123,
        before_version: "0.2.12".into(),
        status: ReloadStatus::Failed("host closed".into()),
    }])
    .join("\n");
    assert!(failed.contains("Brave 157 (browser_pid 99)"), "{failed}");
    assert!(failed.contains("reload failed (0.2.12): host closed"), "{failed}");
}
