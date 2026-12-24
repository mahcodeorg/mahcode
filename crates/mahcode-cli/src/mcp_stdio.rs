//! Concurrent stdio-to-HTTP JSON-RPC proxy for `mc mcp serve`.
//!
//! Reads newline-delimited JSON-RPC requests from stdin, dispatches each
//! request concurrently to the daemon's `/api/mcp` endpoint with
//! `Accept: application/json, application/x-ndjson`, and streams complete
//! response lines (both NDJSON notifications and final JSON-RPC responses)
//! through a single serialized stdout writer task.

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::error::CliError;

/// Run the stdio proxy over process stdin/stdout against `mcp_url`.
pub async fn serve_stdio(mcp_url: String) -> Result<(), CliError> {
    run_mcp_stdio_proxy(tokio::io::stdin(), tokio::io::stdout(), mcp_url)
        .await
        .map_err(|e| CliError::Daemon(format!("mcp stdio proxy error: {e}")))
}

/// Core stdio proxy loop parameterized over `reader` and `writer` for testing.
pub async fn run_mcp_stdio_proxy<R, W>(
    reader: R,
    mut writer: W,
    mcp_url: String,
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let client = reqwest::Client::new();
    let (line_tx, mut line_rx) = mpsc::unbounded_channel::<String>();

    let writer_handle = tokio::spawn(async move {
        while let Some(mut line) = line_rx.recv().await {
            if !line.ends_with('\n') {
                line.push('\n');
            }
            if let Err(e) = writer.write_all(line.as_bytes()).await {
                eprintln!("mcp stdio write error: {e}");
                break;
            }
            if let Err(e) = writer.flush().await {
                eprintln!("mcp stdio flush error: {e}");
                break;
            }
        }
    });

    let mut buf_reader = BufReader::new(reader);
    let mut in_flight = JoinSet::new();
    let mut line = String::new();

    loop {
        line.clear();
        let n = buf_reader.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        while in_flight.try_join_next().is_some() {}

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let body = trimmed.to_string();
        let client = client.clone();
        let url = mcp_url.clone();
        let tx = line_tx.clone();
        in_flight.spawn(async move {
            forward_request(&client, &url, body, &tx).await;
        });
    }

    while in_flight.join_next().await.is_some() {}
    drop(line_tx);
    let _ = writer_handle.await;
    Ok(())
}

async fn forward_request(
    client: &reqwest::Client,
    mcp_url: &str,
    body: String,
    line_tx: &mpsc::UnboundedSender<String>,
) {
    let is_notification = is_jsonrpc_notification(&body);
    let request_id = request_id_from_body(&body);
    let mut request = client
        .post(mcp_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, application/x-ndjson");
    if let Ok(session) = std::env::var(mahcode_core::env_scrub::CALLER_SESSION_ENV) {
        request = request.header("X-Mahcode-Session-Id", session);
    }
    let res = request
        .body(body)
        .send()
        .await;

    let mut resp = match res {
        Ok(resp) => resp,
        Err(e) => {
            if is_notification {
                eprintln!("mcp stdio notification error: {e}");
            } else {
                send_proxy_error(
                    line_tx,
                    request_id,
                    format!("failed to proxy to mahcode daemon: {e}"),
                );
            }
            return;
        }
    };

    if is_notification {
        return;
    }

    let mut buf = Vec::<u8>::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                buf.extend_from_slice(&chunk);
                drain_complete_lines(&mut buf, line_tx);
            }
            Ok(None) => {
                flush_remaining(&mut buf, line_tx);
                break;
            }
            Err(e) => {
                eprintln!("mcp stdio response stream error: {e}");
                break;
            }
        }
    }
}

fn drain_complete_lines(buf: &mut Vec<u8>, line_tx: &mpsc::UnboundedSender<String>) {
    while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
        let raw: Vec<u8> = buf.drain(..=pos).collect();
        let text = String::from_utf8_lossy(&raw);
        let trimmed = text.trim_end_matches(['\r', '\n']);
        if !trimmed.is_empty() {
            let _ = line_tx.send(trimmed.to_string());
        }
    }
}

fn flush_remaining(buf: &mut Vec<u8>, line_tx: &mpsc::UnboundedSender<String>) {
    if buf.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(buf);
    let trimmed = text.trim_end_matches(['\r', '\n']);
    if !trimmed.is_empty() {
        let _ = line_tx.send(trimmed.to_string());
    }
    buf.clear();
}

pub(crate) fn is_jsonrpc_notification(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.as_object().map(|obj| obj.contains_key("method") && !obj.contains_key("id")))
        .unwrap_or(false)
}

pub(crate) fn request_id_from_body(body: &str) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("id").cloned())
        .unwrap_or(serde_json::Value::Null)
}

fn send_proxy_error(
    line_tx: &mpsc::UnboundedSender<String>,
    id: serde_json::Value,
    message: String,
) {
    let err_json = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": -32603,
            "message": message,
        }
    });
    let _ = line_tx.send(err_json.to_string());
}

#[cfg(test)]
#[path = "mcp_stdio_tests.rs"]
mod tests;
