//! Wire formats shared by the native host, the daemon bridge and the
//! extension.
//!
//! - **Native messaging** (extension ⇄ host): 4-byte little-endian length
//!   prefix + UTF-8 JSON, as Chrome defines it.
//! - **Socket** (daemon ⇄ host): one JSON object per line.
//!
//! Requests are `{"id", "tool", "args"}`; replies are
//! `{"id", "result": {"content": [...], "isError"}}` or `{"id", "error"}`.
//! `content` items follow MCP: `{"type":"text","text"}` and
//! `{"type":"image","data","mimeType"}`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Native messaging host name registered with the browsers.
pub const NATIVE_HOST_NAME: &str = "dev.mahcode.browser";

/// ID of the mahcode extension, fixed by the `key` in its `manifest.json`.
pub const EXTENSION_ID: &str = "bojpmkekkpnccfmlfnmjbomceikioike";

/// Origin Chrome passes to the host as its first argument.
pub fn extension_origin() -> String {
    format!("chrome-extension://{EXTENSION_ID}/")
}

/// Chrome caps messages *to* the extension at 1 MiB; messages from the
/// extension (screenshots) may be up to 64 MiB.
pub const MAX_TO_EXTENSION: usize = 1024 * 1024;
pub const MAX_FROM_EXTENSION: usize = 64 * 1024 * 1024;

/// Directory holding one socket per connected browser.
pub fn socket_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("browser")
}

/// Read one native-messaging frame. `Ok(None)` on clean EOF.
pub async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    max_len: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match reader.read_exact(&mut len).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > max_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("native message of {len} bytes exceeds the {max_len}-byte limit"),
        ));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await?;
    Ok(Some(payload))
}

/// Write one native-messaging frame and flush it.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, payload: &[u8]) -> std::io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame too large"))?;
    writer.write_all(&len.to_le_bytes()).await?;
    writer.write_all(payload).await?;
    writer.flush().await
}

/// What a connected browser reports about itself (extension `hello`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrowserInfo {
    /// Product name, e.g. `"Google Chrome"`, `"Brave"`.
    #[serde(default)]
    pub name: String,
    /// Browser version string.
    #[serde(default)]
    pub version: String,
    /// Extension version.
    #[serde(default)]
    pub extension_version: String,
    /// Host process id (filled by the host).
    #[serde(default)]
    pub pid: u32,
    /// Parent browser process id (Chrome main process, filled by the host).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_pid: Option<u32>,
    /// Chrome `--user-data-dir` profile directory, when present on the parent browser argv.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_data_dir: Option<String>,
    /// Optional extension capabilities advertised in `hello` (e.g. `["reload"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
}

impl BrowserInfo {
    /// Whether the connected extension advertised the `"reload"` capability in `hello`.
    pub fn supports_reload(&self) -> bool {
        self.capabilities.iter().any(|cap| cap == "reload")
    }
}

/// A tool call routed to the extension.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrowserRequest {
    pub id: u64,
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

/// Tool output in MCP shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrowserResult {
    #[serde(default)]
    pub content: Vec<Value>,
    #[serde(default, rename = "isError")]
    pub is_error: bool,
}

/// A reply to a [`BrowserRequest`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrowserReply {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<BrowserResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
