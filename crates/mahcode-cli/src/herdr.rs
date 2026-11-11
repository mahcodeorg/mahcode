//! Report TUI session state to the herdr terminal workspace manager.
//!
//! Inside a herdr pane (`HERDR_ENV=1`) the TUI claims the pane as agent
//! `mahcode`, mirrors idle/working/blocked into herdr's agent sidebar, and
//! registers `mahcode tui --session <id>` as the pane's resume command so a
//! herdr server restart reopens the same session. Servers older than herdr
//! 0.9.5 ignore `resume_argv` but still show the agent in the sidebar.
//!
//! Every send is best-effort: a missing or unresponsive herdr socket never
//! disturbs the TUI.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mahcode_core::SessionId;
use mahcode_tui::{App, TuiModal};
use serde_json::{Value, json};

/// Stable reporter identity; herdr reserves the `herdr:` prefix for itself.
const SOURCE: &str = "custom:mahcode";
/// Agent label shown in herdr's sidebar and `herdr agent list`.
const AGENT: &str = "mahcode";
/// Upper bound for each socket write/read so a stalled herdr cannot freeze
/// the TUI loop.
const IO_TIMEOUT: Duration = Duration::from_millis(250);

/// The pane state last mirrored into herdr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PaneReport {
    pub(crate) session: Option<SessionId>,
    pub(crate) state: &'static str,
    pub(crate) title: String,
}

/// Map the TUI's view of the active session onto herdr's agent states.
pub(crate) fn pane_report(app: &App) -> PaneReport {
    let state = match app.active_modal {
        Some(TuiModal::Question(_) | TuiModal::Permission(_)) => "blocked",
        _ if app.is_running => "working",
        _ => "idle",
    };
    PaneReport {
        session: app.active_session_id,
        state,
        title: app.session_title.clone(),
    }
}

/// Pushes pane state changes to the herdr socket API.
pub struct HerdrReporter {
    socket_path: PathBuf,
    pane_id: String,
    resume_prefix: Vec<String>,
    last: Option<PaneReport>,
    last_seq: u64,
}

impl HerdrReporter {
    /// Build a reporter when running inside a herdr pane, otherwise `None`.
    ///
    /// `address` is the remote daemon the TUI is attached to; it is carried
    /// into the resume command (the bearer token deliberately is not, since
    /// herdr persists the command in its session file).
    pub fn from_env(address: Option<&str>) -> Option<Self> {
        if std::env::var("HERDR_ENV").ok()? != "1" {
            return None;
        }
        let socket_path = PathBuf::from(std::env::var_os("HERDR_SOCKET_PATH")?);
        let pane_id = std::env::var("HERDR_PANE_ID")
            .ok()
            .filter(|id| !id.is_empty())?;
        Some(Self::new(socket_path, pane_id, address))
    }

    pub(crate) fn new(socket_path: PathBuf, pane_id: String, address: Option<&str>) -> Self {
        let mut resume_prefix = vec!["mahcode".to_owned(), "tui".to_owned()];
        if let Some(address) = address {
            resume_prefix.extend(["--address".to_owned(), address.to_owned()]);
        }
        Self {
            socket_path,
            pane_id,
            resume_prefix,
            last: None,
            last_seq: 0,
        }
    }

    /// Report the app's current state if it changed since the last report.
    pub fn sync(&mut self, app: &App) {
        let report = pane_report(app);
        if self.last.as_ref() == Some(&report) {
            return;
        }
        let previous = self.last.replace(report.clone());
        let session = report.session.map(|id| id.to_string());

        // The state report must come first: herdr only accepts a resume
        // command from the source that currently holds the pane.
        self.send(
            "pane.report_agent",
            json!({ "state": report.state, "agent_session_id": session }),
        );

        let session_changed = previous.as_ref().map(|p| p.session) != Some(report.session);
        if let (true, Some(session)) = (session_changed, session) {
            let mut resume_argv = self.resume_prefix.clone();
            resume_argv.extend(["--session".to_owned(), session.clone()]);
            self.send(
                "pane.report_agent_session",
                json!({ "agent_session_id": session, "resume_argv": resume_argv }),
            );
        }

        let title_changed = previous.map(|p| p.title) != Some(report.title.clone());
        if title_changed && !report.title.is_empty() {
            self.send("pane.report_metadata", json!({ "title": report.title }));
        }
    }

    /// Hand the pane back to herdr on a deliberate TUI exit, clearing the
    /// agent label and resume command.
    pub fn release(&mut self) {
        if self.last.take().is_some() {
            self.send("pane.release_agent", json!({}));
        }
    }

    /// Strictly increasing sequence; herdr drops reports whose `seq` does
    /// not exceed the previous one from the same source.
    fn next_seq(&mut self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        self.last_seq = now.max(self.last_seq + 1);
        self.last_seq
    }

    fn send(&mut self, method: &str, mut params: Value) {
        let seq = self.next_seq();
        if let Some(fields) = params.as_object_mut() {
            fields.insert("pane_id".into(), json!(self.pane_id));
            fields.insert("source".into(), json!(SOURCE));
            fields.insert("agent".into(), json!(AGENT));
            fields.insert("seq".into(), json!(seq));
        }
        let request = json!({ "id": format!("mahcode:{seq}"), "method": method, "params": params });
        if let Err(e) = write_request(&self.socket_path, &request) {
            tracing::debug!("herdr {method} failed: {e}");
        }
    }
}

/// Send one newline-delimited request and wait briefly for herdr's reply.
#[cfg(unix)]
fn write_request(socket_path: &Path, request: &Value) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket_path)?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    writeln!(stream, "{request}")?;
    let mut reply = String::new();
    BufReader::new(&stream).read_line(&mut reply)?;
    if reply.contains("\"error\"") {
        tracing::debug!("herdr rejected request: {}", reply.trim());
    }
    Ok(())
}

/// herdr only runs on Unix-like systems.
#[cfg(not(unix))]
fn write_request(_socket_path: &Path, _request: &Value) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, unix))]
#[path = "herdr_tests.rs"]
mod tests;
