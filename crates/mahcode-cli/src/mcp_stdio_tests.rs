//! Unit tests for [`crate::mcp_stdio`].

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use super::{is_jsonrpc_notification, request_id_from_body, run_mcp_stdio_proxy};

async fn spawn_mock_mcp_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut req_buf = vec![0u8; 8192];
                let n = stream.read(&mut req_buf).await.unwrap_or(0);
                let req_text = String::from_utf8_lossy(&req_buf[..n]);
                let accept_ndjson = req_text
                    .lines()
                    .any(|l| l.to_ascii_lowercase().starts_with("accept:") && l.contains("application/x-ndjson"));
                let body = req_text.split("\r\n\r\n").nth(1).unwrap_or("");

                if body.contains("\"stream\":true") && accept_ndjson {
                    let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(headers.as_bytes()).await;

                    let chunks = [
                        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/session_stream\",\"params\":{\"seq\":1,\"type\":\"text_delta\",\"delta\":\"hi\"}}\n",
                        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/session_stream\",\"params\":{\"seq\":2,\"type\":\"turn_done\",\"timed_out\":false}}\n",
                        "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n",
                    ];
                    for chunk in chunks {
                        let frame = format!("{:x}\r\n{chunk}\r\n", chunk.len());
                        let _ = stream.write_all(frame.as_bytes()).await;
                        let _ = stream.flush().await;
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    let _ = stream.write_all(b"0\r\n\r\n").await;
                } else {
                    let resp_body = "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"pong\":true}}";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
        }
    });
    (format!("http://{addr}/api/mcp"), handle)
}

#[tokio::test]
async fn stdio_proxy_forwards_ndjson_lines_in_order_and_plain_json() {
    let (url, server) = spawn_mock_mcp_server().await;

    let (mut client_in, proxy_in) = tokio::io::duplex(4096);
    let (proxy_out, mut client_out) = tokio::io::duplex(4096);

    let proxy_handle = tokio::spawn(async move {
        run_mcp_stdio_proxy(proxy_in, proxy_out, url).await.unwrap();
    });

    // First send plain JSON request, then NDJSON streaming request, then close stdin.
    let req_plain = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n";
    let req_stream = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"send_message\",\"arguments\":{\"stream\":true,\"wait\":true}}}\n";
    client_in.write_all(req_plain.as_bytes()).await.unwrap();
    client_in.flush().await.unwrap();

    let mut out_reader = BufReader::new(&mut client_out);
    let mut first_line = String::new();
    out_reader.read_line(&mut first_line).await.unwrap();
    let plain_val: serde_json::Value = serde_json::from_str(first_line.trim()).unwrap();
    assert_eq!(plain_val["id"], 2);
    assert_eq!(plain_val["result"]["pong"], true);

    client_in.write_all(req_stream.as_bytes()).await.unwrap();
    client_in.flush().await.unwrap();
    drop(client_in); // EOF; proxy must still wait for in-flight request to finish.

    let mut streamed = Vec::new();
    loop {
        let mut line = String::new();
        let n = out_reader.read_line(&mut line).await.unwrap();
        if n == 0 {
            break;
        }
        streamed.push(serde_json::from_str::<serde_json::Value>(line.trim()).unwrap());
    }

    assert_eq!(streamed.len(), 3);
    assert_eq!(streamed[0]["params"]["seq"], 1);
    assert_eq!(streamed[0]["params"]["type"], "text_delta");
    assert_eq!(streamed[1]["params"]["seq"], 2);
    assert_eq!(streamed[1]["params"]["type"], "turn_done");
    assert_eq!(streamed[2]["id"], 1);
    assert_eq!(streamed[2]["result"]["ok"], true);

    proxy_handle.await.unwrap();
    server.abort();
}

#[test]
fn request_id_from_body_extracts_id_or_falls_back_to_null() {
    assert_eq!(
        request_id_from_body(r#"{"jsonrpc":"2.0","id":42,"method":"ping"}"#),
        serde_json::json!(42)
    );
    assert_eq!(
        request_id_from_body(r#"{"jsonrpc":"2.0","id":"req-9","method":"ping"}"#),
        serde_json::json!("req-9")
    );
    assert_eq!(
        request_id_from_body(r#"{"jsonrpc":"2.0","method":"ping"}"#),
        serde_json::Value::Null
    );
    assert_eq!(request_id_from_body("not json"), serde_json::Value::Null);
}

#[test]
fn is_jsonrpc_notification_detects_notifications() {
    assert!(is_jsonrpc_notification(
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
    ));
    assert!(is_jsonrpc_notification(
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#
    ));
    assert!(!is_jsonrpc_notification(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#
    ));
    assert!(!is_jsonrpc_notification(
        r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#
    ));
    assert!(!is_jsonrpc_notification(r#"{"jsonrpc":"2.0","result":{}}"#));
    assert!(!is_jsonrpc_notification("not json"));
}

#[tokio::test]
async fn stdio_proxy_suppresses_output_for_notifications() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen_methods = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen_methods_srv = std::sync::Arc::clone(&seen_methods);

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let seen = std::sync::Arc::clone(&seen_methods_srv);
            tokio::spawn(async move {
                let mut req_buf = vec![0u8; 8192];
                let n = stream.read(&mut req_buf).await.unwrap_or(0);
                let req_text = String::from_utf8_lossy(&req_buf[..n]);
                let body = req_text.split("\r\n\r\n").nth(1).unwrap_or("");
                let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
                let method = parsed["method"].as_str().unwrap().to_string();
                let id = parsed.get("id").cloned().unwrap_or(serde_json::Value::Null);
                seen.lock().unwrap().push(method.clone());

                let resp_body = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "method": method },
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let url = format!("http://{addr}/api/mcp");
    let (mut client_in, proxy_in) = tokio::io::duplex(4096);
    let (proxy_out, mut client_out) = tokio::io::duplex(4096);

    let proxy_handle = tokio::spawn(async move {
        run_mcp_stdio_proxy(proxy_in, proxy_out, url).await.unwrap();
    });

    let msgs = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n",
    );
    client_in.write_all(msgs.as_bytes()).await.unwrap();
    client_in.flush().await.unwrap();
    drop(client_in);

    let mut out_reader = BufReader::new(&mut client_out);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        let n = out_reader.read_line(&mut line).await.unwrap();
        if n == 0 {
            break;
        }
        lines.push(serde_json::from_str::<serde_json::Value>(line.trim()).unwrap());
    }

    proxy_handle.await.unwrap();
    server.abort();

    assert_eq!(lines.len(), 2, "expected exactly 2 stdout lines, got: {lines:?}");
    let mut ids: Vec<i64> = lines.iter().map(|v| v["id"].as_i64().unwrap()).collect();
    ids.sort();
    assert_eq!(ids, vec![1, 2]);

    let mut methods = seen_methods.lock().unwrap().clone();
    methods.sort();
    assert_eq!(
        methods,
        vec!["initialize", "notifications/initialized", "tools/list"],
        "notification must still be POSTed to the server"
    );
}
