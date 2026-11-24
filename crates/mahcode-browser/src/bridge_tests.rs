use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use tokio::io::{DuplexStream, duplex};

use super::bridge::{BridgeError, BrowserBridge, BrowserPin};
use super::host::{run_host_with_identity, socket_path};
use super::process_info::ParentBrowserInfo;
use super::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};

async fn start_fake_browser(
    dir: &std::path::Path,
    host_pid: u32,
    browser_pid: Option<u32>,
    user_data_dir: Option<&str>,
    name: &str,
) -> (DuplexStream, DuplexStream, tokio::task::JoinHandle<()>) {
    let (mut ext_out, host_in) = duplex(1 << 20);
    let (host_out, ext_in) = duplex(1 << 20);
    let host_dir = dir.to_owned();
    let parent = ParentBrowserInfo {
        browser_pid,
        user_data_dir: user_data_dir.map(str::to_owned),
    };
    let task = tokio::spawn(async move {
        run_host_with_identity(host_in, host_out, &host_dir, host_pid, parent, Arc::new(|_| {}))
            .await
            .unwrap();
    });
    let socket = socket_path(dir, host_pid);
    for _ in 0..100 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let hello = json!({"type": "hello", "name": name, "version": "157.0", "extension_version": "0.2.2"});
    write_frame(&mut ext_out, hello.to_string().as_bytes()).await.unwrap();
    (ext_out, ext_in, task)
}

async fn recv_frame(ext_in: &mut DuplexStream) -> Value {
    let frame = read_frame(ext_in, MAX_FROM_EXTENSION).await.unwrap().unwrap();
    serde_json::from_slice(&frame).unwrap()
}

#[tokio::test]
async fn no_sockets_means_no_browser() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = BrowserBridge::new(dir.path().join("browser"));
    assert!(bridge.browsers().await.is_empty());
    assert_eq!(bridge.target("s").await, Err(BridgeError::NoBrowser));
}

#[tokio::test]
async fn stale_sockets_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    let stale = dir.path().join("4242.sock");
    {
        // Bind and drop: the file stays but nobody listens.
        let _listener = std::os::unix::net::UnixListener::bind(&stale).unwrap();
    }
    assert!(stale.exists());
    let bridge = BrowserBridge::new(dir.path().to_owned());
    assert!(bridge.browsers().await.is_empty());
    assert!(!stale.exists());
}

#[tokio::test]
async fn selecting_an_unknown_browser_fails() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = BrowserBridge::new(dir.path().to_owned());
    assert_eq!(bridge.select("s", 1).await, Err(BridgeError::UnknownBrowser(1)));
}

#[tokio::test]
async fn pin_by_browser_pid_and_user_data_dir_locks_session_and_never_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let bot_profile = dir.path().join("bot-profile");
    std::fs::create_dir(&bot_profile).unwrap();
    let bot_link = dir.path().join("bot-link");
    std::os::unix::fs::symlink(&bot_profile, &bot_link).unwrap();

    // User's default Chrome (no user_data_dir) + Bot's Playwright Chromium.
    let (_user_out, _user_in, _user_host) =
        start_fake_browser(dir.path(), 10001, Some(20001), None, "Google Chrome").await;
    let (mut bot_out, mut bot_in, bot_host) = start_fake_browser(
        dir.path(),
        10002,
        Some(20002),
        Some(&bot_profile.to_string_lossy()),
        "Chromium",
    )
    .await;

    let bridge = Arc::new(BrowserBridge::new(dir.path().to_owned()));

    // Empty pin rejected.
    assert_eq!(bridge.pin("s1", BrowserPin::default()).await, Err(BridgeError::InvalidPin));

    // Pin by symlinked user_data_dir matches the bot's Chromium.
    let pinned = bridge
        .pin(
            "s1",
            BrowserPin {
                user_data_dir: Some(bot_link.to_string_lossy().into_owned()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(pinned.info.pid, 10002);
    assert_eq!(pinned.info.browser_pid, Some(20002));

    // Model cannot override the pin with browser_select (neither to user Chrome nor self).
    assert!(matches!(
        bridge.select("s1", 10001).await,
        Err(BridgeError::BrowserPinned(_))
    ));
    assert!(matches!(
        bridge.select("s1", 10002).await,
        Err(BridgeError::BrowserPinned(_))
    ));

    // Tool call goes strictly to the bot's Chromium.
    let caller = Arc::clone(&bridge);
    let call = tokio::spawn(async move {
        caller
            .call("s1", "ping", json!({}), Arc::new(AtomicBool::new(false)))
            .await
    });
    let req = recv_frame(&mut bot_in).await;
    assert_eq!(req["tool"], "ping");
    let reply = json!({"id": req["id"], "result": {"content": [{"type": "text", "text": "bot-pong"}]}});
    write_frame(&mut bot_out, reply.to_string().as_bytes()).await.unwrap();
    let res = call.await.unwrap().unwrap();
    assert_eq!(res.content[0]["text"], "bot-pong");

    // Pin a second session by browser_pid.
    let pinned_s2 = bridge
        .pin("s2", BrowserPin { browser_pid: Some(20002), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(pinned_s2.info.pid, 10002);

    // Bot browser disconnects while user's Chrome stays connected: calls MUST fail, never fall back!
    drop(bot_out);
    bot_host.await.unwrap();
    drop(bot_in);

    assert!(matches!(
        bridge.target("s1").await,
        Err(BridgeError::PinnedBrowserDisconnected(_))
    ));
    assert!(matches!(
        bridge.target("s2").await,
        Err(BridgeError::PinnedBrowserDisconnected(_))
    ));

    // Reconnecting native host (new host pid 10003) from the SAME bot Chrome still matches!
    let (_bot2_out, _bot2_in, _bot2_host) = start_fake_browser(
        dir.path(),
        10003,
        Some(20002),
        Some(&bot_profile.to_string_lossy()),
        "Chromium",
    )
    .await;
    assert_eq!(bridge.target("s1").await.unwrap().info.pid, 10003);
    assert_eq!(bridge.target("s2").await.unwrap().info.pid, 10003);
}

#[tokio::test]
async fn pin_by_host_pid_fails_when_host_restarts_with_new_pid() {
    let dir = tempfile::tempdir().unwrap();
    let (_user_out, _user_in, _user_host) =
        start_fake_browser(dir.path(), 11001, Some(21001), None, "Google Chrome").await;
    let (bot_out, bot_in, bot_host) =
        start_fake_browser(dir.path(), 11002, Some(21002), None, "Chromium").await;

    let bridge = BrowserBridge::new(dir.path().to_owned());
    let pinned = bridge
        .pin("s-host", BrowserPin { pid: Some(11002), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(pinned.info.pid, 11002);

    drop(bot_out);
    bot_host.await.unwrap();
    drop(bot_in);

    assert!(matches!(
        bridge.target("s-host").await,
        Err(BridgeError::PinnedBrowserDisconnected(_))
    ));
}
