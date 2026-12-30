//! Pure model for the server switcher rows: ordering, status dots, shortcuts, and labels.
//!
//! Mirrors `frontend/src/components/layout/sidebar/serverTabModel.ts`.

use super::auth::AuthState;
use super::probes::Probe;
use crate::ui::State;

/// Maximum number of servers reachable with Cmd/Ctrl+digit.
pub const MAX_SHORTCUT: usize = 9;

/// Dot colour: green / amber / red / grey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Connected,
    Connecting,
    Error,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRow {
    pub id: String,
    pub name: String,
    pub relay: bool,
    pub active: bool,
    pub status: RowStatus,
    /// 1-based position used by Cmd/Ctrl+N, or `None` past the ninth row.
    pub shortcut: Option<u8>,
    pub status_text: String,
}

/// Strips the trailing `" (via relay)"` suffix that pairing adds to relay server names.
pub fn row_label(name: &str) -> String {
    const SUFFIX: &str = "(via relay)";
    let trimmed_end = name.trim_end();
    if trimmed_end.len() >= SUFFIX.len() {
        let start = trimmed_end.len() - SUFFIX.len();
        if trimmed_end.is_char_boundary(start) && trimmed_end[start..].eq_ignore_ascii_case(SUFFIX)
        {
            let without = trimmed_end[..start].trim_end();
            if !without.is_empty() {
                return without.to_owned();
            }
        }
    }
    name.to_owned()
}

/// Status of one server row. Auth problems always win (`Error`).
pub fn row_status(
    active: bool,
    auth: AuthState,
    online: bool,
    probe: Option<Probe>,
    missing_credentials: bool,
) -> RowStatus {
    if auth != AuthState::Ok {
        return RowStatus::Error;
    }
    if active {
        return if online {
            RowStatus::Connected
        } else {
            RowStatus::Connecting
        };
    }
    if missing_credentials {
        return RowStatus::Idle;
    }
    match probe {
        Some(Probe::Ok) => RowStatus::Connected,
        Some(Probe::Unreachable | Probe::Rejected) => RowStatus::Error,
        None => RowStatus::Idle,
    }
}

pub fn status_text(status: RowStatus, auth: AuthState) -> &'static str {
    status_text_for(status, auth, false)
}

pub fn status_text_for(status: RowStatus, auth: AuthState, relay: bool) -> &'static str {
    match auth {
        AuthState::TokenRejected => {
            if relay {
                "pair again"
            } else {
                "token rejected"
            }
        }
        AuthState::Throttled { .. } => "locked out",
        AuthState::Ok => match status {
            RowStatus::Connected => "connected",
            RowStatus::Connecting => "connecting",
            RowStatus::Error => "unreachable",
            RowStatus::Idle => "status unknown",
        },
    }
}

/// How many servers there are and how many of them are connected, without building the rows
/// (the status bar asks on every frame).
pub fn server_counts(state: &State) -> (usize, usize) {
    let mut reachable = 0;
    let mut total = 0;
    if state.active_server_id.is_none() && !state.source_name.is_empty() {
        total += 1;
        reachable += usize::from(
            row_status(true, state.auth, state.online, None, false) == RowStatus::Connected,
        );
    }
    for server in &state.servers.servers {
        let active = state.active_server_id.as_deref() == Some(server.id.as_str());
        let auth = if active { state.auth } else { AuthState::Ok };
        let missing_credentials = server.has_token
            && !server.remember_token
            && !state.session_tokens.contains_key(&server.id);
        let relay = server.is_relay();
        let probe = if active || relay {
            None
        } else {
            state.probes.get(&server.id).copied()
        };
        total += 1;
        reachable += usize::from(
            row_status(active, auth, state.online, probe, missing_credentials)
                == RowStatus::Connected,
        );
    }
    (reachable, total)
}

/// Builds the ordered list of server rows from `state`.
///
/// When running against an ephemeral `--url` / `MAHCODE_URL` (`active_server_id` is `None`),
/// the first row is that address, marked active with an empty `id`.
pub fn server_rows(state: &State) -> Vec<ServerRow> {
    let mut rows = Vec::new();
    if state.active_server_id.is_none() && !state.source_name.is_empty() {
        let status = row_status(true, state.auth, state.online, None, false);
        rows.push(ServerRow {
            id: String::new(),
            name: state.source_name.clone(),
            relay: false,
            active: true,
            status,
            shortcut: Some(1),
            status_text: status_text(status, state.auth).to_owned(),
        });
    }
    for server in &state.servers.servers {
        let active = state.active_server_id.as_deref() == Some(server.id.as_str());
        let auth = if active { state.auth } else { AuthState::Ok };
        let missing_credentials = server.has_token
            && !server.remember_token
            && !state.session_tokens.contains_key(&server.id);
        let relay = server.is_relay();
        let probe = if active || relay {
            None
        } else {
            state.probes.get(&server.id).copied()
        };
        let status = row_status(active, auth, state.online, probe, missing_credentials);
        let index = rows.len();
        let shortcut = (index < MAX_SHORTCUT).then(|| (index + 1) as u8);
        rows.push(ServerRow {
            id: server.id.clone(),
            name: row_label(&server.name),
            relay,
            active,
            status,
            shortcut,
            status_text: status_text_for(status, auth, relay).to_owned(),
        });
    }
    rows
}
