//! Daemon side of the browser link: finds connected browsers by their host
//! sockets and routes tool calls to one of them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::protocol::{BrowserInfo, BrowserReply, BrowserResult, socket_dir};

const INFO_TIMEOUT: Duration = Duration::from_secs(2);
/// Generous ceiling for one browser action (page loads, `wait` actions).
pub const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// One browser whose native host is listening.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectedBrowser {
    pub socket: PathBuf,
    pub info: BrowserInfo,
    /// Socket creation time; the newest browser is the default target.
    pub connected_at: SystemTime,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum BridgeError {
    #[error(
        "No browser is connected. Open Chrome (or Brave/Edge/Arc) with the mahcode extension \
         loaded; run `mahcode browser install` once and `mahcode browser doctor` to check the setup."
    )]
    NoBrowser,
    #[error("browser {0} is not connected (see list_connected_browsers)")]
    UnknownBrowser(u32),
    #[error("browser connection failed: {0}")]
    Io(String),
    #[error("browser did not answer within {0} seconds")]
    Timeout(u64),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Extension(String),
}

/// Routes browser tool calls; shared by every session of the daemon.
pub struct BrowserBridge {
    socket_dir: PathBuf,
    /// Browser (host pid) picked per session with `select_browser`.
    selected: Mutex<HashMap<String, u32>>,
}

impl BrowserBridge {
    pub fn new(socket_dir: PathBuf) -> Self {
        Self { socket_dir, selected: Mutex::new(HashMap::new()) }
    }

    /// The daemon-wide bridge over `<mahcode config>/browser`.
    pub fn global() -> Arc<Self> {
        static GLOBAL: OnceLock<Arc<BrowserBridge>> = OnceLock::new();
        Arc::clone(GLOBAL.get_or_init(|| {
            Arc::new(Self::new(socket_dir(&mahcode_agent::discovery::mahcode_config_dir())))
        }))
    }

    /// Browsers whose host answers, newest first. Stale sockets (host gone)
    /// are removed.
    pub async fn browsers(&self) -> Vec<ConnectedBrowser> {
        let Ok(entries) = std::fs::read_dir(&self.socket_dir) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("sock") {
                continue;
            }
            let connected_at = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            match query_info(&path).await {
                Ok(info) => found.push(ConnectedBrowser { socket: path, info, connected_at }),
                Err(InfoError::Stale) => {
                    let _ = std::fs::remove_file(&path);
                }
                Err(InfoError::Unresponsive) => {}
            }
        }
        found.sort_by_key(|b| std::cmp::Reverse(b.connected_at));
        found
    }

    /// Pin `session` to the browser whose host has `pid`.
    pub async fn select(&self, session: &str, pid: u32) -> Result<ConnectedBrowser, BridgeError> {
        let browser = self
            .browsers()
            .await
            .into_iter()
            .find(|b| b.info.pid == pid)
            .ok_or(BridgeError::UnknownBrowser(pid))?;
        self.selected.lock().expect("selection lock").insert(session.to_owned(), pid);
        Ok(browser)
    }

    /// The browser `session` talks to: its pinned one, else the newest.
    pub async fn target(&self, session: &str) -> Result<ConnectedBrowser, BridgeError> {
        let browsers = self.browsers().await;
        let pinned = self.selected.lock().expect("selection lock").get(session).copied();
        if let Some(pid) = pinned {
            return browsers
                .into_iter()
                .find(|b| b.info.pid == pid)
                .ok_or(BridgeError::UnknownBrowser(pid));
        }
        browsers.into_iter().next().ok_or(BridgeError::NoBrowser)
    }

    /// Run `tool` in the session's browser. `session` also names the
    /// session's tab group in the extension.
    pub async fn call(
        &self,
        session: &str,
        tool: &str,
        args: Value,
        cancel: Arc<AtomicBool>,
    ) -> Result<BrowserResult, BridgeError> {
        let browser = self.target(session).await?;
        let request = json!({"id": 1, "tool": tool, "args": args, "session": session});
        let exchange = exchange(&browser.socket, &request);
        let cancelled = async {
            while !cancel.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        tokio::select! {
            reply = tokio::time::timeout(CALL_TIMEOUT, exchange) => {
                let reply = reply.map_err(|_| BridgeError::Timeout(CALL_TIMEOUT.as_secs()))??;
                match (reply.result, reply.error) {
                    (_, Some(error)) => Err(BridgeError::Extension(error)),
                    (Some(result), None) => Ok(result),
                    (None, None) => Err(BridgeError::Extension("empty reply from the extension".into())),
                }
            }
            () = cancelled => Err(BridgeError::Cancelled),
        }
    }
}

enum InfoError {
    /// Nobody listens on the socket: the host exited without cleanup.
    Stale,
    /// Something listens but did not answer in time.
    Unresponsive,
}

async fn query_info(path: &Path) -> Result<BrowserInfo, InfoError> {
    let Ok(stream) = UnixStream::connect(path).await else {
        return Err(InfoError::Stale);
    };
    let reply = tokio::time::timeout(INFO_TIMEOUT, async move {
        let line = round_trip(stream, &json!({"id": 0, "type": "info"})).await.ok()?;
        serde_json::from_value::<BrowserInfo>(line.get("info")?.clone()).ok()
    })
    .await;
    match reply {
        Ok(Some(info)) => Ok(info),
        _ => Err(InfoError::Unresponsive),
    }
}

async fn exchange(path: &Path, request: &Value) -> Result<BrowserReply, BridgeError> {
    let stream = UnixStream::connect(path)
        .await
        .map_err(|e| BridgeError::Io(e.to_string()))?;
    let reply = round_trip(stream, request).await.map_err(|e| BridgeError::Io(e.to_string()))?;
    serde_json::from_value(reply).map_err(|e| BridgeError::Io(format!("bad reply: {e}")))
}

/// Send one request line and read lines until the reply with its id.
async fn round_trip(stream: UnixStream, request: &Value) -> std::io::Result<Value> {
    let (read_half, mut write_half) = stream.into_split();
    let mut line = request.to_string();
    line.push('\n');
    write_half.write_all(line.as_bytes()).await?;
    let mut lines = BufReader::new(read_half).lines();
    while let Some(line) = lines.next_line().await? {
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if value.get("id") == request.get("id") {
            return Ok(value);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::UnexpectedEof,
        "browser host closed the connection",
    ))
}
