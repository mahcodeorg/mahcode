//! `mahcode browser host`: the native messaging host Chrome launches for the
//! mahcode extension.
//!
//! It relays between the extension (length-prefixed JSON on stdio) and any
//! number of local socket clients (the daemon's bridge, `mahcode browser
//! doctor`). Request ids are rewritten to host-wide ids so concurrent
//! clients never see each other's replies. The host exits when the browser
//! closes stdin, removing its socket.
//!
//! The only unsolicited message the extension may send (besides `hello`) is
//! `{type: "stop", session}`: the user pressed Stop on a controlled tab. The
//! host hands a syntactically valid session id to its [`StopHandler`] (which
//! cancels that session's turn in the daemon) and drops everything else.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use mahcode_core::model::SessionId;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, mpsc};
use tracing::{debug, warn};

use crate::process_info::{ParentBrowserInfo, detect_parent_browser};
use crate::protocol::{BrowserInfo, MAX_FROM_EXTENSION, MAX_TO_EXTENSION, read_frame, write_frame};

/// Cancels the running turn of a session; called when the user presses Stop
/// in the page. Must not block (spawn the request) and must not print to
/// stdout, which carries native messaging frames.
pub type StopHandler = Arc<dyn Fn(SessionId) + Send + Sync>;

/// The session of an unsolicited `{type: "stop", session}` frame, or `None`
/// when the frame is not a stop or its session is not a valid session id.
pub fn stop_request(message: &Value) -> Option<SessionId> {
    if message.get("type").and_then(Value::as_str) != Some("stop") {
        return None;
    }
    let session = message.get("session")?.as_str()?;
    if session.len() != 36 {
        return None;
    }
    SessionId::from_str(session).ok()
}

/// A client waiting for the extension's reply to one of its requests.
struct Pending {
    client: mpsc::UnboundedSender<String>,
    client_id: Value,
}

#[derive(Default)]
struct HostState {
    info: BrowserInfo,
    next_id: u64,
    pending: HashMap<u64, Pending>,
}

/// Socket path for this host process.
pub fn socket_path(socket_dir: &Path, pid: u32) -> PathBuf {
    socket_dir.join(format!("{pid}.sock"))
}

/// Run the host until the browser closes `stdin`.
pub async fn run_host<R, W>(
    stdin: R,
    stdout: W,
    socket_dir: &Path,
    on_stop: StopHandler,
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    run_host_with_identity(
        stdin,
        stdout,
        socket_dir,
        std::process::id(),
        detect_parent_browser(),
        on_stop,
    )
    .await
}

/// Like [`run_host`], with explicit host/parent identity (for multi-browser tests).
pub async fn run_host_with_identity<R, W>(
    stdin: R,
    stdout: W,
    socket_dir: &Path,
    pid: u32,
    parent: ParentBrowserInfo,
    on_stop: StopHandler,
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let path = socket_path(socket_dir, pid);
    let listener = bind_private(socket_dir, &path)?;
    let state = Arc::new(Mutex::new(HostState {
        info: BrowserInfo {
            pid,
            browser_pid: parent.browser_pid,
            user_data_dir: parent.user_data_dir,
            ..BrowserInfo::default()
        },
        ..HostState::default()
    }));

    let (to_extension, outgoing) = mpsc::unbounded_channel::<Vec<u8>>();
    let writer = tokio::spawn(write_to_extension(stdout, outgoing));
    let accept = tokio::spawn(accept_clients(listener, Arc::clone(&state), to_extension));
    let result = read_from_extension(stdin, Arc::clone(&state), on_stop).await;

    accept.abort();
    writer.abort();
    let _ = std::fs::remove_file(&path);
    result
}

/// Bind the socket inside a `0700` directory with `0600` permissions.
fn bind_private(socket_dir: &Path, path: &Path) -> std::io::Result<UnixListener> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(socket_dir)?;
    std::fs::set_permissions(socket_dir, std::fs::Permissions::from_mode(0o700))?;
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

async fn write_to_extension<W: AsyncWrite + Unpin>(
    mut stdout: W,
    mut outgoing: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    while let Some(frame) = outgoing.recv().await {
        if let Err(error) = write_frame(&mut stdout, &frame).await {
            warn!(%error, "browser host: writing to the extension failed");
            return;
        }
    }
}

async fn read_from_extension<R: AsyncRead + Unpin>(
    mut stdin: R,
    state: Arc<Mutex<HostState>>,
    on_stop: StopHandler,
) -> std::io::Result<()> {
    while let Some(frame) = read_frame(&mut stdin, MAX_FROM_EXTENSION).await? {
        let Ok(mut message) = serde_json::from_slice::<Value>(&frame) else {
            warn!("browser host: ignoring a non-JSON message from the extension");
            continue;
        };
        if message.get("type").and_then(Value::as_str) == Some("hello") {
            let mut state = state.lock().await;
            let pid = state.info.pid;
            let browser_pid = state.info.browser_pid;
            let user_data_dir = state.info.user_data_dir.clone();
            state.info = serde_json::from_value(message).unwrap_or_default();
            state.info.pid = pid;
            state.info.browser_pid = browser_pid;
            state.info.user_data_dir = user_data_dir;
            debug!(browser = %state.info.name, "browser host: extension connected");
            continue;
        }
        if message.get("type").and_then(Value::as_str) == Some("stop") {
            match stop_request(&message) {
                Some(session) => {
                    debug!(%session, "browser host: stop requested in the page");
                    on_stop(session);
                }
                None => warn!("browser host: ignoring a stop without a valid session id"),
            }
            continue;
        }
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(pending) = state.lock().await.pending.remove(&id) else {
            continue;
        };
        message["id"] = pending.client_id;
        let _ = pending.client.send(message.to_string());
    }
    Ok(())
}

async fn accept_clients(
    listener: UnixListener,
    state: Arc<Mutex<HostState>>,
    to_extension: mpsc::UnboundedSender<Vec<u8>>,
) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(serve_client(stream, Arc::clone(&state), to_extension.clone()));
            }
            Err(error) => {
                warn!(%error, "browser host: accept failed");
                return;
            }
        }
    }
}

async fn serve_client(
    stream: UnixStream,
    state: Arc<Mutex<HostState>>,
    to_extension: mpsc::UnboundedSender<Vec<u8>>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let (replies, mut reply_rx) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        while let Some(line) = reply_rx.recv().await {
            if write_half.write_all(line.as_bytes()).await.is_err()
                || write_half.write_all(b"\n").await.is_err()
            {
                return;
            }
        }
    });

    let mut lines = BufReader::new(read_half).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            let _ = replies.send(json!({"error": "invalid JSON"}).to_string());
            continue;
        };
        let client_id = request.get("id").cloned().unwrap_or(Value::Null);
        if request.get("type").and_then(Value::as_str) == Some("info") {
            let info = state.lock().await.info.clone();
            let _ = replies.send(json!({"id": client_id, "info": info}).to_string());
            continue;
        }
        if request.get("type").and_then(Value::as_str) == Some("reload") {
            let host_id = {
                let mut state = state.lock().await;
                state.next_id += 1;
                let id = state.next_id;
                state
                    .pending
                    .insert(id, Pending { client: replies.clone(), client_id: client_id.clone() });
                id
            };
            let frame = json!({"id": host_id, "type": "reload"}).to_string();
            if to_extension.send(frame.into_bytes()).is_err() {
                state.lock().await.pending.remove(&host_id);
                let _ = replies
                    .send(json!({"id": client_id, "error": "extension disconnected"}).to_string());
            }
            continue;
        }
        let Some(tool) = request.get("tool").and_then(Value::as_str) else {
            let _ = replies.send(json!({"id": client_id, "error": "missing tool"}).to_string());
            continue;
        };
        let host_id = {
            let mut state = state.lock().await;
            state.next_id += 1;
            let id = state.next_id;
            state.pending.insert(id, Pending { client: replies.clone(), client_id: client_id.clone() });
            id
        };
        let args = request.get("args").cloned().unwrap_or_else(|| json!({}));
        let session = request.get("session").cloned().unwrap_or(Value::Null);
        let frame =
            json!({"id": host_id, "tool": tool, "args": args, "session": session}).to_string();
        if frame.len() > MAX_TO_EXTENSION {
            state.lock().await.pending.remove(&host_id);
            let _ = replies.send(
                json!({"id": client_id, "error": "request exceeds the 1 MiB native messaging limit"})
                    .to_string(),
            );
            continue;
        }
        if to_extension.send(frame.into_bytes()).is_err() {
            state.lock().await.pending.remove(&host_id);
            let _ = replies.send(json!({"id": client_id, "error": "extension disconnected"}).to_string());
        }
    }
    // The client hung up: forget its outstanding requests so their late
    // replies (and the sender clones they hold) do not keep the writer alive.
    state
        .lock()
        .await
        .pending
        .retain(|_, pending| !pending.client.same_channel(&replies));
    drop(replies);
    let _ = writer.await;
}
