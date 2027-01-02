//! Import the old web store into the native server list and token vault.

use std::{io, path::Path};

use serde::Deserialize;

use super::{
    app_id::FINAL_APP_ID,
    relay::{RelayInfo, RelaySecrets},
    servers::{self, Server, ServerList, Token, TokenVault},
};

const IMPORT: &str = "legacy_server_import_v1";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyServer {
    id: String,
    name: String,
    base_url: String,
    kind: Option<String>,
    relay: Option<RelayInfo>,
    has_token: Option<bool>,
    #[serde(rename = "rememberToken")]
    _remember_token: Option<bool>,
    token: Option<String>,
}

#[derive(Debug)]
pub struct Entry {
    server: Server,
    inline: Option<Token>,
}

impl Entry {
    fn account(&self) -> String {
        let kind = if self.server.is_relay() {
            "relay"
        } else {
            "token"
        };
        format!("mahcode.{kind}.v1.{}", self.server.id)
    }
}

fn address(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.as_str().trim_end_matches('/').to_owned())
}

fn entry(value: serde_json::Value) -> Option<Entry> {
    let old: LegacyServer = serde_json::from_value(value).ok()?;
    if old.id.is_empty() || old.name.trim().is_empty() {
        return None;
    }
    let base_url = address(&old.base_url)?;
    let mut server = Server {
        id: old.id,
        name: old.name,
        base_url,
        has_token: old.has_token.unwrap_or(false),
        remember_token: false,
        extra: Default::default(),
    };
    match (old.kind.as_deref(), old.relay) {
        (None | Some("direct"), None) => {}
        (Some("relay"), Some(relay)) => {
            address(&relay.relay_url)?;
            relay.daemon_key_bytes().ok()?;
            if relay.machine_id.is_empty() || relay.device_id.is_empty() {
                return None;
            }
            server.extra.insert("kind".into(), "relay".into());
            server
                .extra
                .insert("relay".into(), serde_json::to_value(relay).ok()?);
            server.has_token = true;
        }
        _ => return None,
    }
    let inline = old
        .token
        .filter(|s| !s.trim().is_empty() && !server.is_relay())
        .map(Token::new);
    server.has_token |= inline.is_some();
    Some(Entry { server, inline })
}

pub fn parse(raw: &str) -> Vec<Entry> {
    serde_json::from_str::<Vec<serde_json::Value>>(raw)
        .unwrap_or_default()
        .into_iter()
        .filter_map(entry)
        .collect()
}

/// Only a missing journal admits new rows. Later launches can finish writing credentials for
/// the exact imported rows that still exist.
pub fn merge(list: &mut ServerList, entries: &[Entry], selected: Option<&str>) -> Vec<Server> {
    if let Some(pending) = list.extra.get(IMPORT) {
        return serde_json::from_value::<Vec<Server>>(pending.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|row| list.servers.contains(row))
            .collect();
    }
    let default_list = list.servers.as_slice() == [Server::local()];
    let preserve_selection = !default_list && list.selected.is_some();
    // The automatic entry should not mask an imported entry for the same daemon.
    if default_list && !entries.is_empty() {
        list.servers.clear();
        list.selected = None;
    }
    let existing_count = list.servers.len();
    let mut pending = Vec::new();
    for entry in entries {
        let row = &entry.server;
        let existing = list
            .servers
            .iter()
            .find(|saved| saved.id == row.id)
            .or_else(|| {
                list.servers[..existing_count]
                    .iter()
                    .find(|saved| address(&saved.base_url).as_deref() == Some(&row.base_url))
            });
        let id = match existing {
            Some(saved) => saved.id.clone(),
            None => {
                let mut row = row.clone();
                row.remember_token = row.has_token;
                if row.has_token {
                    pending.push(row.clone());
                }
                let id = row.id.clone();
                list.servers.push(row);
                id
            }
        };
        if !preserve_selection && selected == Some(row.id.as_str()) {
            list.selected = Some(id);
        }
    }
    if list.selected.is_none() {
        list.selected = list.servers.first().map(|row| row.id.clone());
    }
    pending
}

pub fn needed(id: &str, list: &ServerList) -> bool {
    id == FINAL_APP_ID
        && !list
            .extra
            .get(IMPORT)
            .and_then(serde_json::Value::as_array)
            .is_some_and(Vec::is_empty)
}

#[derive(Debug)]
pub enum Credential {
    Found(Token),
    Missing,
    Retry,
}

fn pending_value(rows: &[Server]) -> io::Result<serde_json::Value> {
    serde_json::to_value(rows).map_err(Into::into)
}

/// The journal and rows are written together before any vault operation. If interrupted,
/// the next launch can finish writing missing credentials without copying rows again.
pub fn apply(
    id: &str,
    path: &Path,
    mut list: ServerList,
    entries: &[Entry],
    selected: Option<&str>,
    vault: &dyn TokenVault,
    mut legacy: impl FnMut(&str, &Server) -> Credential,
) -> io::Result<()> {
    if !needed(id, &list) {
        return Ok(());
    }
    let pending = merge(&mut list, entries, selected);
    let initial = !list.extra.contains_key(IMPORT);
    if initial {
        list.extra.insert(IMPORT.into(), pending_value(&pending)?);
        servers::save(path, &list)?;
    }
    let mut retry = Vec::new();
    for row in pending {
        let token = match vault.read(&row.id) {
            Ok(Some(_)) => continue,
            Ok(None) => entries
                .iter()
                .find(|e| e.server.id == row.id && e.server.base_url == row.base_url)
                .map_or(Credential::Missing, |entry| {
                    entry
                        .inline
                        .clone()
                        .map_or_else(|| legacy(&entry.account(), &row), Credential::Found)
                }),
            Err(_) => Credential::Retry,
        };
        match token {
            Credential::Retry => retry.push(row),
            Credential::Missing => {}
            Credential::Found(token) => {
                if valid_credential(&row, &token) && vault.write(&row.id, &token).is_err() {
                    retry.push(row);
                }
            }
        }
    }
    list.extra.insert(IMPORT.into(), pending_value(&retry)?);
    servers::save(path, &list)
}

fn valid_credential(row: &Server, token: &Token) -> bool {
    if row.is_relay() {
        RelaySecrets::from_token(token)
            .is_ok_and(|s| !s.client_token.is_empty() && s.device_private_key_bytes().is_ok())
    } else {
        !token.expose().trim().is_empty() && servers::can_send_token(&row.base_url)
    }
}

/// A reply that arrives after startup can fill an empty vault slot for an unchanged row.
/// The destination must implement create-only storage because the running app can save a token.
pub fn save_late(path: &Path, row: &Server, reply: Credential, insert: impl FnOnce(&str, &Token)) {
    let Credential::Found(token) = reply else {
        return;
    };
    if !valid_credential(row, &token) {
        return;
    }
    let unchanged = std::fs::read(path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<ServerList>(&raw).ok())
        .is_some_and(|list| list.servers.contains(row));
    if unchanged {
        insert(&row.id, &token);
    }
}

/// The reader owns any platform dialog. A late reply goes to the supplied handler, and
/// a timeout is terminal for this account so it does not display another dialog next launch.
pub fn read_with_late_reply(
    timeout: std::time::Duration,
    read: impl FnOnce() -> Credential + Send + 'static,
    late: impl FnOnce(Credential) + Send + 'static,
) -> Credential {
    use std::sync::mpsc::{self, RecvTimeoutError};
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(read());
    });
    match rx.recv_timeout(timeout) {
        Ok(reply) => reply,
        Err(RecvTimeoutError::Disconnected) => Credential::Retry,
        Err(RecvTimeoutError::Timeout) => {
            std::thread::spawn(move || {
                if let Ok(reply) = rx.recv() {
                    late(reply);
                }
            });
            Credential::Missing
        }
    }
}
