//! Tests for bearer token middleware, redirect stripping, wss:// TLS, and 401/429 refusal.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use mahcode_app::model::api::Client;
use mahcode_app::model::servers::Token;
use mahcode_app::model::socket::{Incoming, Socket, ws_url};
use mahcode_app::model::wire::{Command, ServerMessage};
use rustls::pki_types::PrivatePkcs8KeyDer;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Connector, Message};

const PATIENCE: Duration = Duration::from_secs(5);

fn read_http_request(stream: &mut std::net::TcpStream) -> (String, Vec<(String, String)>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut req_line = String::new();
    reader.read_line(&mut req_line).unwrap();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
        }
    }
    (req_line.trim().to_owned(), headers)
}

#[test]
fn ws_url_handles_http_https_and_paths() {
    let a = ws_url("http://127.0.0.1:4040").unwrap();
    assert_eq!(a.url, "ws://127.0.0.1:4040/api/ws");
    assert_eq!(a.connect_addr, "127.0.0.1:4040");
    assert!(!a.use_tls);

    let b = ws_url("https://host.example/some/path/").unwrap();
    assert_eq!(b.url, "wss://host.example/some/path/api/ws");
    assert_eq!(b.connect_addr, "host.example:443");
    assert!(b.use_tls);

    let c = ws_url("https://[::1]:8443/prefix").unwrap();
    assert_eq!(c.url, "wss://[::1]:8443/prefix/api/ws");
    assert_eq!(c.connect_addr, "[::1]:8443");
    assert!(c.use_tls);
}

#[test]
fn http_client_sends_token_on_loopback_and_strips_on_redirect() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let target_addr = target.local_addr().unwrap();
    let target_auth = Arc::new(Mutex::new(None::<String>));
    let target_auth_c = target_auth.clone();
    let t_thread = std::thread::spawn(move || {
        let (mut stream, _) = target.accept().unwrap();
        let (_, headers) = read_http_request(&mut stream);
        *target_auth_c.lock().unwrap() = headers
            .into_iter()
            .find(|(k, _)| k == "authorization")
            .map(|(_, v)| v);
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]");
    });

    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin_addr = origin.local_addr().unwrap();
    let origin_auth = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let origin_auth_c = origin_auth.clone();
    let o_thread = std::thread::spawn(move || {
        // Request 1: /api/bots -> verify bearer token
        let (mut stream, _) = origin.accept().unwrap();
        let (_, headers) = read_http_request(&mut stream);
        origin_auth_c.lock().unwrap().push(
            headers
                .into_iter()
                .find(|(k, _)| k == "authorization")
                .map(|(_, v)| v),
        );
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]");

        // Request 2: redirect to target server on a different port
        let (mut stream, _) = origin.accept().unwrap();
        let _ = read_http_request(&mut stream);
        let resp = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://{target_addr}/api/bots\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(resp.as_bytes());
    });

    let client = Client::with_token(
        &format!("http://{origin_addr}"),
        Some(Token::new("tok-abc")),
    );
    assert_eq!(client.bots().unwrap(), vec![]);
    assert!(client.bots().is_ok());

    o_thread.join().unwrap();
    t_thread.join().unwrap();

    assert_eq!(
        origin_auth.lock().unwrap()[0].as_deref(),
        Some("Bearer tok-abc")
    );
    assert_eq!(target_auth.lock().unwrap().as_deref(), None);
}

#[test]
fn socket_reports_401_and_429_as_refused_once() {
    for status in [401u16, 429u16] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        let _socket = Socket::start_with_token(&url, Some(Token::new("bad")), move |ev| {
            let _ = tx.send(ev);
        })
        .unwrap();

        let (mut stream, _) = server.accept().unwrap();
        let (_, headers) = read_http_request(&mut stream);
        let auth = headers
            .iter()
            .find(|(k, _)| k == "authorization")
            .map(|(_, v)| v.as_str());
        assert_eq!(auth, Some("Bearer bad"));
        let reason = if status == 401 {
            "Unauthorized"
        } else {
            "Too Many Requests"
        };
        let resp =
            format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let _ = stream.write_all(resp.as_bytes());

        assert_eq!(
            rx.recv_timeout(PATIENCE).unwrap(),
            Incoming::Refused { status }
        );
        // No immediate retry storm after Refused (waits 15s).
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}

#[test]
fn socket_connects_over_wss_with_path_and_token() {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let cert_der = certified.cert.der().clone();
    let key_der = PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der());

    let server_config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert_der.clone()], key_der.into())
            .unwrap(),
    );

    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert_der).unwrap();
    let client_config = Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new((String::new(), None::<String>)));
    let seen_c = seen.clone();

    let server_thread = std::thread::spawn(move || {
        let (tcp, _) = listener.accept().unwrap();
        tcp.set_read_timeout(Some(PATIENCE)).unwrap();
        let conn = rustls::ServerConnection::new(server_config).unwrap();
        let tls = rustls::StreamOwned::new(conn, tcp);
        let mut ws = tungstenite::accept_hdr(tls, |req: &Request, resp: Response| {
            let auth = req
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            *seen_c.lock().unwrap() = (req.uri().path().to_owned(), auth);
            Ok::<Response, ErrorResponse>(resp)
        })
        .unwrap();

        let msg = ws.read().unwrap();
        let val: serde_json::Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        assert_eq!(val["command"], "watch");

        for delta in ["one", "two"] {
            let ev = serde_json::json!({
                "kind": "event",
                "type": "token_delta",
                "session_id": "s1",
                "message_id": "m1",
                "delta": delta
            });
            ws.send(Message::text(ev.to_string())).unwrap();
        }
        ws.flush().unwrap();
        std::thread::sleep(Duration::from_millis(200));
    });

    let (tx, rx) = mpsc::channel();
    let url = format!("https://localhost:{port}/nested/prefix");
    let socket = Socket::start_with_connector(
        &url,
        Some(Token::new("wss-secret")),
        Some(Connector::Rustls(client_config)),
        move |ev| {
            let _ = tx.send(ev);
        },
    )
    .unwrap();

    assert_eq!(rx.recv_timeout(PATIENCE).unwrap(), Incoming::Up);
    socket.send(Command::Watch {
        session_ids: vec!["s1".into()],
    });

    let mut events = Vec::new();
    while events.len() < 2 {
        match rx.recv_timeout(PATIENCE).unwrap() {
            Incoming::Messages(batch) => events.extend(batch),
            other => panic!("unexpected socket event: {other:?}"),
        }
    }
    assert!(events.iter().all(|m| matches!(m, ServerMessage::Event(_))));

    drop(socket);
    server_thread.join().unwrap();

    let (path, auth) = seen.lock().unwrap().clone();
    assert_eq!(path, "/nested/prefix/api/ws");
    assert_eq!(auth.as_deref(), Some("Bearer wss-secret"));
}
