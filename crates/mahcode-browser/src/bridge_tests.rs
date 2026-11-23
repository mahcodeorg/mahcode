use super::bridge::{BridgeError, BrowserBridge};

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
