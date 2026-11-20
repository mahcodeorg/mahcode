//! Relay-backed MCP client (`mc mcp pair` and `mc mcp serve --relay <name>`).
//!
//! Connects to a remote mahcode daemon over a mahcode relay using Noise IK
//! end-to-end encryption, pairing via `mahcode://pair` links and proxying
//! stdio JSON-RPC 2.0 MCP requests to `POST /api/mcp`.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::{SinkExt, StreamExt};
use mahcode_server::relay_proto::ids::{b64url, decode_key};
use mahcode_server::relay_proto::inner::{Inner, Reassembler, chunk_message};
use mahcode_server::relay_proto::noise::{Handshake, Purpose, Transport, prologue, sas};
use mahcode_server::relay_proto::pairing::{PairLink, gate_hash};
use mahcode_server::relay_proto::{CLIENT_PROTOCOL, PAIR_PROTOCOL_PREFIX, TOKEN_PROTOCOL_PREFIX};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::error::CliError;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const PAIR_APPROVAL_TIMEOUT: Duration = Duration::from_secs(180);
const MCP_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

type WsSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Saved credentials for connecting to a remote daemon through a relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayProfile {
    pub relay_url: String,
    pub machine_id: String,
    pub machine_name: String,
    pub daemon_key: String,
    pub device_private_key: String,
    pub client_token: String,
}

/// Validate a relay profile name (`[a-zA-Z0-9._-]`, no empty, `/`, `\`, or `..`).
pub fn validate_profile_name(name: &str) -> Result<&str, CliError> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(CliError::Config(format!(
            "invalid relay profile name '{name}': use only ASCII letters, digits, '-', '_', or '.' (no '/', '..', or empty)"
        )));
    }
    Ok(name)
}

/// Derive a safe profile name from a remote machine label when `--name` is omitted.
pub fn default_profile_name(raw: &str) -> String {
    let mut sanitized: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    while sanitized.contains("..") {
        sanitized = sanitized.replace("..", "-");
    }
    let trimmed = sanitized.trim_matches(|c| c == '-' || c == '.');
    if trimmed.is_empty() {
        "relay".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Convert an `http(s)://` relay base URL into a `ws(s)://` base URL without trailing slash.
pub fn ws_base(relay_url: &str) -> Result<String, CliError> {
    let trimmed = relay_url.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        Ok(format!("wss://{rest}"))
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        Ok(format!("ws://{rest}"))
    } else if trimmed.starts_with("wss://") || trimmed.starts_with("ws://") {
        Ok(trimmed.to_string())
    } else {
        Err(CliError::Config(format!(
            "invalid relay URL '{relay_url}': expected http:// or https://"
        )))
    }
}

/// Directory storing saved relay MCP client profiles (`~/.config/mahcode/relay-clients`).
pub fn profiles_dir() -> Result<PathBuf, CliError> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .ok_or_else(|| CliError::Config("HOME environment variable is not set".into()))?;
    Ok(PathBuf::from(home).join(".config/mahcode/relay-clients"))
}

/// Save a [`RelayProfile`] under `<dir>/<name>.json` with `0700` dir and `0600` file permissions.
pub fn save_profile_to_dir(
    dir: &Path,
    name: &str,
    profile: &RelayProfile,
) -> Result<PathBuf, CliError> {
    let valid = validate_profile_name(name)?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }

    let path = dir.join(format!("{valid}.json"));
    let json = serde_json::to_string_pretty(profile)
        .map_err(|e| CliError::Config(format!("failed to serialize relay profile: {e}")))?;

    let mut opts = OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path)?;
    file.write_all(json.as_bytes())?;
    file.write_all(b"\n")?;
    file.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(path)
}

/// Load a [`RelayProfile`] from `<dir>/<name>.json`.
pub fn load_profile_from_dir(dir: &Path, name: &str) -> Result<RelayProfile, CliError> {
    let valid = validate_profile_name(name)?;
    let path = dir.join(format!("{valid}.json"));
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        CliError::Config(format!(
            "cannot read relay profile '{valid}' at {}: {e}",
            path.display()
        ))
    })?;
    serde_json::from_str(&raw).map_err(|e| {
        CliError::Config(format!(
            "invalid relay profile '{valid}' at {}: {e}",
            path.display()
        ))
    })
}

struct RelayChannel {
    socket: WsSocket,
    transport: Transport,
    reassembler: Reassembler,
    handshake_hash: [u8; 32],
}

impl RelayChannel {
    async fn connect(
        ws_url: &str,
        protocols: &[String],
        machine_id: &str,
        purpose: Purpose,
        device_key: &[u8; 32],
        daemon_pub: &[u8; 32],
    ) -> Result<Self, CliError> {
        let mut request = ws_url
            .into_client_request()
            .map_err(|e| CliError::Config(format!("invalid relay WebSocket URL '{ws_url}': {e}")))?;
        let proto_header = HeaderValue::from_str(&protocols.join(", "))
            .map_err(|e| CliError::Config(format!("invalid WebSocket subprotocol header: {e}")))?;
        request
            .headers_mut()
            .insert("sec-websocket-protocol", proto_header);

        let (mut socket, _) = tokio::time::timeout(
            HANDSHAKE_TIMEOUT,
            tokio_tungstenite::connect_async(request),
        )
        .await
        .map_err(|_| CliError::Daemon(format!("timed out connecting to relay {ws_url}")))?
        .map_err(|e| CliError::Daemon(format!("failed to connect to relay {ws_url}: {e}")))?;

        let prologue = prologue(machine_id, purpose);
        let mut handshake = Handshake::initiator(device_key, daemon_pub, &prologue)
            .map_err(|e| CliError::Daemon(format!("noise handshake init failed: {e}")))?;
        let msg1 = handshake
            .write()
            .map_err(|e| CliError::Daemon(format!("noise handshake write failed: {e}")))?;
        socket
            .send(Message::Binary(msg1.into()))
            .await
            .map_err(|e| CliError::Daemon(format!("failed to send handshake: {e}")))?;

        let msg2 = loop {
            let next = tokio::time::timeout(HANDSHAKE_TIMEOUT, socket.next())
                .await
                .map_err(|_| CliError::Daemon("timed out waiting for relay handshake".into()))?;
            match next {
                Some(Ok(Message::Binary(bytes))) => break bytes,
                Some(Ok(Message::Close(frame))) => {
                    let detail = frame.map_or_else(
                        || "closed".to_string(),
                        |f| format!("closed ({} {})", u16::from(f.code), f.reason),
                    );
                    return Err(CliError::Daemon(format!(
                        "relay rejected connection during handshake: {detail}"
                    )));
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    return Err(CliError::Daemon(format!("relay WebSocket error: {e}")));
                }
                None => {
                    return Err(CliError::Daemon(
                        "relay closed connection during handshake".into(),
                    ));
                }
            }
        };

        handshake
            .read(&msg2)
            .map_err(|e| CliError::Daemon(format!("noise handshake read failed: {e}")))?;
        let (transport, handshake_hash) = handshake
            .finish()
            .map_err(|e| CliError::Daemon(format!("noise handshake finish failed: {e}")))?;

        Ok(Self {
            socket,
            transport,
            reassembler: Reassembler::default(),
            handshake_hash,
        })
    }

    async fn send(&mut self, message: &Inner) -> Result<(), CliError> {
        for chunk in chunk_message(&message.to_bytes()) {
            let ciphertext = self
                .transport
                .encrypt(&chunk)
                .map_err(|e| CliError::Daemon(format!("noise encrypt failed: {e}")))?;
            self.socket
                .send(Message::Binary(ciphertext.into()))
                .await
                .map_err(|e| CliError::Daemon(format!("relay send failed: {e}")))?;
        }
        Ok(())
    }

    async fn recv(&mut self, timeout: Duration) -> Result<Inner, CliError> {
        loop {
            let next = tokio::time::timeout(timeout, self.socket.next())
                .await
                .map_err(|_| CliError::Daemon("timed out waiting for relay message".into()))?;
            match next {
                Some(Ok(Message::Binary(bytes))) => {
                    let plaintext = self
                        .transport
                        .decrypt(&bytes)
                        .map_err(|e| CliError::Daemon(format!("noise decrypt failed: {e}")))?;
                    if let Some(assembled) = self
                        .reassembler
                        .push(&plaintext)
                        .map_err(|e| CliError::Daemon(format!("relay reassembly failed: {e}")))?
                    {
                        return serde_json::from_slice(&assembled).map_err(|e| {
                            CliError::Daemon(format!("invalid inner relay message: {e}"))
                        });
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    let detail = frame.map_or_else(
                        || "closed".to_string(),
                        |f| format!("closed ({} {})", u16::from(f.code), f.reason),
                    );
                    return Err(CliError::Daemon(format!("relay stream {detail}")));
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    return Err(CliError::Daemon(format!("relay WebSocket error: {e}")));
                }
                None => return Err(CliError::Daemon("relay stream closed".into())),
            }
        }
    }
}

/// Pair this CLI with a remote mahcode daemon using a `mahcode://pair` link
/// and save the resulting [`RelayProfile`].
pub async fn pair_relay_profile(
    link_str: &str,
    name: Option<String>,
    device_name: String,
) -> Result<(), CliError> {
    let link = PairLink::parse(link_str)
        .ok_or_else(|| CliError::Config("invalid mahcode://pair link".into()))?;
    let daemon_pub = decode_key(&link.key)
        .ok_or_else(|| CliError::Config("invalid daemon public key in pairing link".into()))?;

    let profile_name = match name {
        Some(n) => {
            validate_profile_name(&n)?;
            n
        }
        None => default_profile_name(&link.name),
    };

    let mut device_key = [0_u8; 32];
    getrandom::getrandom(&mut device_key)
        .map_err(|e| CliError::Config(format!("failed to generate device key: {e}")))?;

    let ws_url = format!("{}/v1/pair/{}", ws_base(&link.relay)?, link.machine);
    let protocols = vec![
        CLIENT_PROTOCOL.to_string(),
        format!("{PAIR_PROTOCOL_PREFIX}{}", gate_hash(&link.machine, &link.code)),
    ];

    let mut channel = RelayChannel::connect(
        &ws_url,
        &protocols,
        &link.machine,
        Purpose::Pair,
        &device_key,
        &daemon_pub,
    )
    .await?;

    let sas_code = sas(&channel.handshake_hash);
    channel
        .send(&Inner::PairRequest {
            v: 1,
            code: link.code.clone(),
            device_name,
            platform: "cli".into(),
        })
        .await?;

    let deadline = tokio::time::Instant::now() + PAIR_APPROVAL_TIMEOUT;
    let mut sas_printed = false;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(CliError::Daemon("timed out waiting for pairing approval".into()));
        }
        match channel.recv(remaining).await? {
            Inner::PairStatus { status } => {
                if status == "waiting_approval" && !sas_printed {
                    println!(
                        "Verification code (SAS): {sas_code}\nApprove this pairing request on the remote daemon."
                    );
                    sas_printed = true;
                }
            }
            Inner::PairResult {
                status,
                client_token,
                machine_id,
                machine_name,
                ..
            } => {
                if status == "approved" {
                    let token = client_token.ok_or_else(|| {
                        CliError::Daemon("pairing approved but daemon omitted client_token".into())
                    })?;
                    let profile = RelayProfile {
                        relay_url: link.relay,
                        machine_id: machine_id.unwrap_or(link.machine),
                        machine_name: machine_name.unwrap_or(link.name),
                        daemon_key: link.key,
                        device_private_key: b64url(&device_key),
                        client_token: token,
                    };
                    let dir = profiles_dir()?;
                    save_profile_to_dir(&dir, &profile_name, &profile)?;
                    println!("Saved relay MCP profile '{profile_name}'");
                    return Ok(());
                }
                return Err(CliError::Daemon(format!("pairing failed: {status}")));
            }
            Inner::Ping { nonce } => {
                channel.send(&Inner::Pong { nonce }).await?;
            }
            _ => {}
        }
    }
}

async fn connect_mcp_channel(profile: &RelayProfile) -> Result<RelayChannel, CliError> {
    let device_key = decode_key(&profile.device_private_key)
        .ok_or_else(|| CliError::Config("invalid device_private_key in relay profile".into()))?;
    let daemon_pub = decode_key(&profile.daemon_key)
        .ok_or_else(|| CliError::Config("invalid daemon_key in relay profile".into()))?;
    let ws_url = format!(
        "{}/v1/connect/{}",
        ws_base(&profile.relay_url)?,
        profile.machine_id
    );
    let protocols = vec![
        CLIENT_PROTOCOL.to_string(),
        format!("{TOKEN_PROTOCOL_PREFIX}{}", profile.client_token),
    ];

    let mut channel = RelayChannel::connect(
        &ws_url,
        &protocols,
        &profile.machine_id,
        Purpose::Connect,
        &device_key,
        &daemon_pub,
    )
    .await?;

    match channel.recv(HANDSHAKE_TIMEOUT).await? {
        Inner::Hello { .. } => Ok(channel),
        other => Err(CliError::Daemon(format!(
            "expected Hello from remote daemon, got {other:?}"
        ))),
    }
}

async fn send_mcp_request(
    channel: &mut RelayChannel,
    req_id: u32,
    json_line: &str,
) -> Result<String, CliError> {
    channel
        .send(&Inner::HttpRequest {
            id: req_id,
            method: "POST".into(),
            path: "/api/mcp".into(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: Some(json_line.to_string()),
            body_b64: None,
        })
        .await?;

    loop {
        match channel.recv(MCP_REQUEST_TIMEOUT).await? {
            Inner::HttpResponse {
                id, body, body_b64, ..
            } if id == req_id => {
                if let Some(text) = body {
                    return Ok(text);
                }
                if let Some(b64) = body_b64 {
                    let bytes = STANDARD.decode(&b64).map_err(|e| {
                        CliError::Daemon(format!("invalid base64 in MCP response: {e}"))
                    })?;
                    return Ok(String::from_utf8_lossy(&bytes).into_owned());
                }
                return Ok(String::new());
            }
            Inner::Error {
                id: Some(id),
                code,
                message,
            } if id == req_id => {
                return Err(CliError::Daemon(format!(
                    "relay request error {code}: {message}"
                )));
            }
            Inner::Ping { nonce } => {
                channel.send(&Inner::Pong { nonce }).await?;
            }
            _ => {}
        }
    }
}

fn jsonrpc_internal_error(request_line: &str, message: &str) -> String {
    let id = serde_json::from_str::<serde_json::Value>(request_line)
        .ok()
        .and_then(|v| v.get("id").cloned())
        .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": -32603,
            "message": message,
        }
    })
    .to_string()
}

/// Serve MCP JSON-RPC 2.0 over stdio by tunneling `POST /api/mcp` through a paired relay profile.
pub async fn serve_mcp_over_relay(name: &str) -> Result<(), CliError> {
    let dir = profiles_dir()?;
    let profile = load_profile_from_dir(&dir, name)?;
    let mut channel = connect_mcp_channel(&profile).await?;

    let mut reader = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut line = String::new();
    let mut next_id: u32 = 1;

    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req_id = next_id;
        next_id = next_id.wrapping_add(1).max(1);

        let result = match send_mcp_request(&mut channel, req_id, trimmed).await {
            Ok(body) => Ok(body),
            Err(_) => match connect_mcp_channel(&profile).await {
                Ok(reconnected) => {
                    channel = reconnected;
                    send_mcp_request(&mut channel, req_id, trimmed).await
                }
                Err(err) => Err(err),
            },
        };

        let out_line = match result {
            Ok(body) => body,
            Err(err) => jsonrpc_internal_error(
                trimmed,
                &format!("failed to proxy to remote mahcode daemon via relay: {err}"),
            ),
        };
        stdout.write_all(out_line.as_bytes()).await?;
        stdout.write_all(b"\n").await?;
        stdout.flush().await?;
    }

    Ok(())
}

#[cfg(test)]
#[path = "mcp_relay_tests.rs"]
mod mcp_relay_tests;
