//! Daemon side of the browser link: finds connected browsers by their host
//! sockets and routes tool calls to one of them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::process_info::normalize_dir_path;
use crate::protocol::{BrowserInfo, BrowserReply, BrowserResult, socket_dir};

const INFO_TIMEOUT: Duration = Duration::from_secs(2);
const RELOAD_ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// Generous ceiling for one browser action (page loads, `wait` actions).
pub const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// External pin locking a session to one specific browser instance.
///
/// Unlike the model's `browser_select`, an external pin cannot be overridden
/// by `browser_select` and never falls back to another browser when the
/// pinned browser disconnects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserPin {
    /// Native-messaging host PID (`BrowserInfo.pid`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Parent browser process PID (`BrowserInfo.browser_pid`, e.g. Chrome PID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_pid: Option<u32>,
    /// Chrome `--user-data-dir` profile directory (`BrowserInfo.user_data_dir`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_data_dir: Option<String>,
}

impl BrowserPin {
    /// Whether no selector field was populated.
    pub fn is_empty(&self) -> bool {
        self.pid.is_none()
            && self.browser_pid.is_none()
            && self.user_data_dir.as_deref().map(str::trim).unwrap_or("").is_empty()
    }

    /// Normalize `user_data_dir` in place so stored pins match cleanly.
    pub fn normalized(mut self) -> Self {
        self.user_data_dir = self
            .user_data_dir
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
            .map(|d| normalize_dir_path(&d));
        self
    }

    /// True when every populated field in this pin matches `info`.
    pub fn matches(&self, info: &BrowserInfo) -> bool {
        if self.is_empty() {
            return false;
        }
        if let Some(pid) = self.pid
            && info.pid != pid
        {
            return false;
        }
        if let Some(browser_pid) = self.browser_pid
            && info.browser_pid != Some(browser_pid)
        {
            return false;
        }
        if let Some(expected_dir) = self.user_data_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let Some(actual_dir) = info.user_data_dir.as_deref() else {
                return false;
            };
            if normalize_dir_path(actual_dir) != normalize_dir_path(expected_dir) {
                return false;
            }
        }
        true
    }

    /// Human-readable selector summary for error messages and diagnostics.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(pid) = self.pid {
            parts.push(format!("pid={pid}"));
        }
        if let Some(browser_pid) = self.browser_pid {
            parts.push(format!("browser_pid={browser_pid}"));
        }
        if let Some(dir) = self.user_data_dir.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push(format!("user_data_dir={dir}"));
        }
        parts.join(", ")
    }
}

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
    #[error("browser {0} is not connected (see browser_list)")]
    UnknownBrowser(u32),
    #[error("browser pin must specify at least one of pid, browser_pid, or user_data_dir")]
    InvalidPin,
    #[error("this session is pinned to browser ({0}) and cannot switch browsers")]
    BrowserPinned(String),
    #[error("pinned browser ({0}) is not connected")]
    PinnedBrowserDisconnected(String),
    #[error("more than one connected browser matches ({0}); narrow the selector")]
    AmbiguousBrowser(String),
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
    /// Browser (host pid) picked per session with `browser_select`.
    selected: Mutex<HashMap<String, u32>>,
    /// External browser pin per session; cannot be changed by `browser_select`
    /// and never falls back to another browser when disconnected.
    pinned: Mutex<HashMap<String, BrowserPin>>,
}

impl BrowserBridge {
    pub fn new(socket_dir: PathBuf) -> Self {
        Self {
            socket_dir,
            selected: Mutex::new(HashMap::new()),
            pinned: Mutex::new(HashMap::new()),
        }
    }

    /// Directory holding `<host_pid>.sock` files.
    pub fn socket_dir(&self) -> &Path {
        &self.socket_dir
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

    /// Verify that `pin` matches exactly one currently connected browser.
    pub async fn resolve_pin(&self, pin: &BrowserPin) -> Result<ConnectedBrowser, BridgeError> {
        let pin = pin.clone().normalized();
        if pin.is_empty() {
            return Err(BridgeError::InvalidPin);
        }
        let mut matches: Vec<ConnectedBrowser> = self
            .browsers()
            .await
            .into_iter()
            .filter(|b| pin.matches(&b.info))
            .collect();
        match matches.len() {
            1 => Ok(matches.remove(0)),
            0 => Err(BridgeError::PinnedBrowserDisconnected(pin.describe())),
            _ => Err(BridgeError::AmbiguousBrowser(pin.describe())),
        }
    }

    /// Store an external pin for `session` without re-querying sockets.
    pub fn store_pin(&self, session: &str, pin: BrowserPin) {
        let normalized = pin.normalized();
        self.pinned.lock().expect("pin lock").insert(session.to_owned(), normalized);
        self.selected.lock().expect("selection lock").remove(session);
    }

    /// Externally pin `session` to the single connected browser matching `pin`.
    pub async fn pin(&self, session: &str, pin: BrowserPin) -> Result<ConnectedBrowser, BridgeError> {
        let normalized = pin.normalized();
        let browser = self.resolve_pin(&normalized).await?;
        self.store_pin(session, normalized);
        Ok(browser)
    }

    /// Active external pin for `session`, if any.
    pub fn pin_for(&self, session: &str) -> Option<BrowserPin> {
        self.pinned.lock().expect("pin lock").get(session).cloned()
    }

    /// Forget any per-session selection or external pin (on session delete).
    pub fn clear_session(&self, session: &str) {
        self.pinned.lock().expect("pin lock").remove(session);
        self.selected.lock().expect("selection lock").remove(session);
    }

    /// Model-initiated selection (`browser_select`) by host pid or browser pid.
    /// Refused when the session has an external pin.
    pub async fn select(&self, session: &str, pid: u32) -> Result<ConnectedBrowser, BridgeError> {
        if let Some(pin) = self.pin_for(session) {
            return Err(BridgeError::BrowserPinned(pin.describe()));
        }
        let browsers = self.browsers().await;
        let browser = browsers
            .iter()
            .find(|b| b.info.pid == pid)
            .or_else(|| browsers.iter().find(|b| b.info.browser_pid == Some(pid)))
            .cloned()
            .ok_or(BridgeError::UnknownBrowser(pid))?;
        self.selected
            .lock()
            .expect("selection lock")
            .insert(session.to_owned(), browser.info.pid);
        Ok(browser)
    }

    /// The browser `session` talks to: its external pin (never falling back),
    /// else its `browser_select` choice, else the newest connected browser.
    pub async fn target(&self, session: &str) -> Result<ConnectedBrowser, BridgeError> {
        let browsers = self.browsers().await;
        if let Some(pin) = self.pin_for(session) {
            let mut matches: Vec<ConnectedBrowser> = browsers
                .into_iter()
                .filter(|b| pin.matches(&b.info))
                .collect();
            return match matches.len() {
                1 => Ok(matches.remove(0)),
                0 => Err(BridgeError::PinnedBrowserDisconnected(pin.describe())),
                _ => Err(BridgeError::AmbiguousBrowser(pin.describe())),
            };
        }
        let selected = self.selected.lock().expect("selection lock").get(session).copied();
        if let Some(pid) = selected {
            return browsers
                .into_iter()
                .find(|b| b.info.pid == pid)
                .ok_or(BridgeError::UnknownBrowser(pid));
        }
        browsers.into_iter().next().ok_or(BridgeError::NoBrowser)
    }

    /// Run `tool` against a specific connected browser socket (used by `doctor`).
    pub async fn call_browser(
        &self,
        browser: &ConnectedBrowser,
        session: &str,
        tool: &str,
        args: Value,
        cancel: Arc<AtomicBool>,
    ) -> Result<BrowserResult, BridgeError> {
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

    /// Ask a connected extension to reload itself from disk via the native host's
    /// `"reload"` control message, waiting for its `{ "ack": true }` reply.
    pub async fn send_reload(&self, browser: &ConnectedBrowser) -> Result<(), BridgeError> {
        let request = json!({"id": 1, "type": "reload"});
        let stream = UnixStream::connect(&browser.socket)
            .await
            .map_err(|e| BridgeError::Io(e.to_string()))?;
        let reply = tokio::time::timeout(RELOAD_ACK_TIMEOUT, round_trip(stream, &request))
            .await
            .map_err(|_| BridgeError::Timeout(RELOAD_ACK_TIMEOUT.as_secs()))?
            .map_err(|e| BridgeError::Io(e.to_string()))?;
        if reply.get("ack").and_then(Value::as_bool) == Some(true) {
            return Ok(());
        }
        if let Some(error) = reply.get("error").and_then(Value::as_str) {
            return Err(BridgeError::Extension(error.to_owned()));
        }
        Err(BridgeError::Extension("extension did not acknowledge reload".into()))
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
        self.call_browser(&browser, session, tool, args, cancel).await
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
