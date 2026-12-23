use std::collections::BTreeMap;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use super::{HttpClient, append_tool_page, read_bounded_line};

#[test]
fn aggregate_tool_catalog_budget_applies_across_pages() {
    let mut catalog = Vec::new();
    let mut catalog_bytes = 0;
    let first_page = vec![json!({"name":"first"})];
    let second_page = vec![json!({"name":"second"})];
    let budget = serde_json::to_vec(&first_page[0]).unwrap().len()
        + serde_json::to_vec(&second_page[0]).unwrap().len()
        - 1;

    append_tool_page(&mut catalog, &mut catalog_bytes, &first_page, budget, 10).unwrap();
    let error =
        append_tool_page(&mut catalog, &mut catalog_bytes, &second_page, budget, 10).unwrap_err();

    assert_eq!(error, format!("tools/list catalog exceeded {budget} bytes"));
    assert_eq!(catalog, first_page);
}

#[test]
fn aggregate_tool_count_budget_applies_across_pages() {
    let mut catalog = Vec::new();
    let mut catalog_bytes = 0;
    let first_page = vec![json!({"name":"first"})];
    let second_page = vec![json!({"name":"second"})];

    append_tool_page(&mut catalog, &mut catalog_bytes, &first_page, 1024, 1).unwrap();
    let error =
        append_tool_page(&mut catalog, &mut catalog_bytes, &second_page, 1024, 1).unwrap_err();

    assert_eq!(error, "tools/list exceeded 1 tools");
    assert_eq!(catalog, first_page);
}

#[tokio::test]
async fn stdio_line_reader_rejects_cap_plus_one_before_growing_past_cap() {
    let (mut writer, reader) = tokio::io::duplex(32);
    let writer_task = tokio::spawn(async move {
        writer.write_all(b"12345 and more data\n").await.unwrap();
    });
    let mut reader = BufReader::new(reader);

    let error = read_bounded_line(&mut reader, 4).await.unwrap_err();

    writer_task.await.unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[tokio::test]
async fn stdio_line_reader_accepts_line_at_cap() {
    let (mut writer, reader) = tokio::io::duplex(8);
    let writer_task = tokio::spawn(async move {
        writer.write_all(b"abc\n").await.unwrap();
    });
    let mut reader = BufReader::new(reader);

    assert_eq!(
        read_bounded_line(&mut reader, 4).await.unwrap(),
        Some(b"abc\n".to_vec())
    );
    writer_task.await.unwrap();
}

async fn call_with_http_body(body_kind: BodyKind) -> Result<Value, String> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let request = read_request(&mut stream).await;
        let request_body = request_body(&request);
        let id = serde_json::from_slice::<Value>(request_body)
            .unwrap()
            .get("id")
            .cloned()
            .unwrap();
        let rpc = json!({"jsonrpc":"2.0", "id":id, "result":{"ok":true}}).to_string();
        let (content_type, body) = match body_kind {
            BodyKind::Json => ("application/json", rpc),
            BodyKind::Sse => (
                "text/event-stream",
                format!("event: message\ndata: {rpc}\n\n"),
            ),
            BodyKind::Oversized => ("application/json", "x".repeat(8 * 1024 * 1024 + 1)),
        };
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
        stream.write_all(body.as_bytes()).await.unwrap();
    });

    let mut client = HttpClient::new(&format!("http://{address}"), &BTreeMap::new(), Default::default()).unwrap();
    let result = client
        .post(json!({"jsonrpc":"2.0", "id":1, "method":"tools/list", "params":{}}))
        .await;
    server.await.unwrap();
    result
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
    let mut request = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let count = stream.read(&mut chunk).await.unwrap();
        assert_ne!(count, 0, "client closed before sending request");
        request.extend_from_slice(&chunk[..count]);
        if let Some(header_end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&request[..header_end]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if request.len() >= header_end + 4 + content_length {
                return request;
            }
        }
    }
}

fn request_body(request: &[u8]) -> &[u8] {
    let header_end = request
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap();
    &request[header_end + 4..]
}

#[derive(Clone, Copy)]
enum BodyKind {
    Json,
    Sse,
    Oversized,
}

#[tokio::test]
async fn accepts_json_and_sse_http_responses_below_the_cap() {
    for kind in [BodyKind::Json, BodyKind::Sse] {
        let response = call_with_http_body(kind).await.unwrap();
        assert_eq!(response.get("jsonrpc").and_then(Value::as_str), Some("2.0"));
        assert_eq!(response.get("result"), Some(&json!({"ok":true})));
    }
}

#[tokio::test]
async fn rejects_http_response_body_over_eight_mib() {
    let error = call_with_http_body(BodyKind::Oversized).await.unwrap_err();
    assert_eq!(error, "MCP HTTP response exceeded 8 MiB");
}
