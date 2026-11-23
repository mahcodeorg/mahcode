//! Stop requests reach the loopback daemon's cancel route, and only it.

use std::str::FromStr;

use mahcode_core::model::SessionId;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{cancel_session, loopback_base_url};
use crate::config::MahcodeConfig;

const SESSION: &str = "0b5c1f0e-6a2d-4f43-9f5e-2c7d8a9b1e23";

fn config(host: &str, port: u16) -> MahcodeConfig {
    MahcodeConfig { server_host: Some(host.to_owned()), server_port: Some(port), ..MahcodeConfig::default() }
}

#[test]
fn only_loopback_daemons_are_contacted() {
    assert_eq!(loopback_base_url(&config("127.0.0.1", 4141)).as_deref(), Some("http://127.0.0.1:4141"));
    assert_eq!(loopback_base_url(&config("localhost", 1)).as_deref(), Some("http://127.0.0.1:1"));
    assert_eq!(loopback_base_url(&config("0.0.0.0", 2)).as_deref(), Some("http://127.0.0.1:2"));
    assert_eq!(loopback_base_url(&config("::1", 3)).as_deref(), Some("http://[::1]:3"));
    assert_eq!(loopback_base_url(&config("192.168.1.10", 4)), None);
    assert_eq!(loopback_base_url(&config("example.com", 5)), None);
}

/// A one-shot HTTP server that records the raw request and answers `status`.
async fn fake_daemon(status: &'static str) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 4096];
        let n = stream.read(&mut buf).await.unwrap();
        let body = format!("{{\"cancelled\":true,\"session_id\":\"{SESSION}\"}}");
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(reply.as_bytes()).await.unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    });
    (base, task)
}

#[tokio::test]
async fn cancel_posts_to_the_session_cancel_route_with_the_token() {
    let (base, daemon) = fake_daemon("200 OK").await;
    let session = SessionId::from_str(SESSION).unwrap();
    cancel_session(&base, Some("secret"), session).await.unwrap();
    let request = daemon.await.unwrap();
    assert!(request.starts_with(&format!("POST /api/sessions/{SESSION}/cancel HTTP/1.1\r\n")), "{request}");
    assert!(request.to_ascii_lowercase().contains("authorization: bearer secret"), "{request}");
}

#[tokio::test]
async fn cancel_reports_daemon_errors() {
    let (base, daemon) = fake_daemon("404 Not Found").await;
    let session = SessionId::from_str(SESSION).unwrap();
    let error = cancel_session(&base, None, session).await.unwrap_err();
    assert!(error.contains("404"), "{error}");
    assert!(!daemon.await.unwrap().to_ascii_lowercase().contains("authorization"));
}
