//! The host relays between socket clients and a fake extension on stdio.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use tokio::io::{DuplexStream, duplex};

use super::bridge::{BridgeError, BrowserBridge};
use super::host::{StopHandler, run_host, socket_path, stop_request};
use super::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};

/// Start a host in `dir`; returns the extension side of its stdio.
async fn start_host(dir: &std::path::Path) -> (DuplexStream, DuplexStream, tokio::task::JoinHandle<()>) {
    start_host_with(dir, Arc::new(|_| {})).await
}

async fn start_host_with(
    dir: &std::path::Path,
    on_stop: StopHandler,
) -> (DuplexStream, DuplexStream, tokio::task::JoinHandle<()>) {
    let (ext_out, host_in) = duplex(1 << 20);
    let (host_out, ext_in) = duplex(1 << 20);
    let host_dir = dir.to_owned();
    let task = tokio::spawn(async move {
        run_host(host_in, host_out, &host_dir, on_stop).await.unwrap();
    });
    let socket = socket_path(dir, std::process::id());
    for _ in 0..100 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    (ext_out, ext_in, task)
}

async fn send(ext_out: &mut DuplexStream, value: Value) {
    write_frame(ext_out, value.to_string().as_bytes()).await.unwrap();
}

async fn receive(ext_in: &mut DuplexStream) -> Value {
    let frame = read_frame(ext_in, MAX_FROM_EXTENSION).await.unwrap().unwrap();
    serde_json::from_slice(&frame).unwrap()
}

#[tokio::test]
async fn bridge_call_reaches_the_extension_and_returns_its_result() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ext_out, mut ext_in, _host) = start_host(dir.path()).await;
    send(&mut ext_out, json!({"type": "hello", "name": "Google Chrome", "version": "142"})).await;

    let bridge = Arc::new(BrowserBridge::new(dir.path().to_owned()));
    let browsers = bridge.browsers().await;
    assert_eq!(browsers.len(), 1);
    assert_eq!(browsers[0].info.name, "Google Chrome");
    assert_eq!(browsers[0].info.pid, std::process::id());

    let caller = Arc::clone(&bridge);
    let call = tokio::spawn(async move {
        caller
            .call("ses", "navigate", json!({"url": "example.com"}), Arc::new(AtomicBool::new(false)))
            .await
    });
    let request = receive(&mut ext_in).await;
    assert_eq!(request["tool"], "navigate");
    assert_eq!(request["args"]["url"], "example.com");
    assert_eq!(request["session"], "ses");
    let reply = json!({"id": request["id"], "result": {"content": [{"type": "text", "text": "loaded"}]}});
    send(&mut ext_out, reply).await;

    let result = call.await.unwrap().unwrap();
    assert_eq!(result.content[0]["text"], "loaded");
    assert!(!result.is_error);
}

#[tokio::test]
async fn extension_errors_surface_as_bridge_errors() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ext_out, mut ext_in, _host) = start_host(dir.path()).await;
    let bridge = Arc::new(BrowserBridge::new(dir.path().to_owned()));
    let caller = Arc::clone(&bridge);
    let call = tokio::spawn(async move {
        caller.call("s", "find", json!({}), Arc::new(AtomicBool::new(false))).await
    });
    let request = receive(&mut ext_in).await;
    send(&mut ext_out, json!({"id": request["id"], "error": "No tab group"})).await;
    assert_eq!(call.await.unwrap(), Err(BridgeError::Extension("No tab group".into())));
}

#[tokio::test]
async fn host_exit_removes_its_socket() {
    let dir = tempfile::tempdir().unwrap();
    let (ext_out, ext_in, host) = start_host(dir.path()).await;
    let socket = socket_path(dir.path(), std::process::id());
    assert!(socket.exists());
    drop(ext_out);
    host.await.unwrap();
    drop(ext_in);
    assert!(!socket.exists());
}

#[tokio::test]
async fn cancellation_stops_a_pending_call() {
    let dir = tempfile::tempdir().unwrap();
    let (_ext_out, mut ext_in, _host) = start_host(dir.path()).await;
    let bridge = Arc::new(BrowserBridge::new(dir.path().to_owned()));
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let call = tokio::spawn(async move { bridge.call("s", "computer", json!({}), flag).await });
    let _ = receive(&mut ext_in).await;
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(call.await.unwrap(), Err(BridgeError::Cancelled));
}

const SESSION: &str = "0b5c1f0e-6a2d-4f43-9f5e-2c7d8a9b1e23";

#[tokio::test]
async fn unsolicited_stop_cancels_exactly_that_session() {
    let dir = tempfile::tempdir().unwrap();
    let (stops, mut stopped) = tokio::sync::mpsc::unbounded_channel();
    let on_stop: StopHandler = Arc::new(move |session| {
        let _ = stops.send(session);
    });
    let (mut ext_out, _ext_in, host) = start_host_with(dir.path(), on_stop).await;

    send(&mut ext_out, json!({"type": "stop", "session": SESSION})).await;
    // Ignored: invalid ids, other unsolicited types, stops for non-sessions.
    for ignored in [
        json!({"type": "stop", "session": "default"}),
        json!({"type": "stop", "session": "../../api/shutdown"}),
        json!({"type": "stop", "session": format!("{{{SESSION}}}")}),
        json!({"type": "stop", "session": 7}),
        json!({"type": "stop"}),
        json!({"type": "cancel", "session": SESSION}),
        json!({"type": "post", "url": "http://127.0.0.1/api/x", "session": SESSION}),
        json!({"id": 99, "type": "stop", "session": "nope"}),
    ] {
        send(&mut ext_out, ignored).await;
    }
    drop(ext_out);
    host.await.unwrap();

    assert_eq!(stopped.recv().await.unwrap().to_string(), SESSION);
    assert!(stopped.try_recv().is_err(), "exactly one stop is forwarded");
}

#[test]
fn stop_request_accepts_only_canonical_session_ids() {
    assert_eq!(stop_request(&json!({"type": "stop", "session": SESSION})).unwrap().to_string(), SESSION);
    let simple = SESSION.replace('-', "");
    assert!(stop_request(&json!({"type": "stop", "session": simple})).is_none());
    assert!(stop_request(&json!({"type": "hello", "session": SESSION})).is_none());
    assert!(stop_request(&json!({"type": "stop", "session": ""})).is_none());
}
