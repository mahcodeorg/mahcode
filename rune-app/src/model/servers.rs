//! Saved list of daemons the user can connect to, URL transport policy, and token vault.
//!
//! Mirrors `frontend/src/store/servers.ts` and `tokenPolicy.ts`. Relay entries and unknown JSON
//! fields are preserved verbatim when `servers.json` is saved, and tokens are never written to
//! disk or shown in `Debug` output.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store;

pub const DEFAULT_SERVER_ID: &str = "local";
pub const DEFAULT_SERVER_NAME: &str = "Local";
pub const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:4040";
pub const SERVERS_FILE: &str = "servers.json";
pub const SERVERS_BROKEN_FILE: &str = "servers.json.broken";
pub const KEYCHAIN_SERVICE: &str = super::app_id::DEV_KEYCHAIN_SERVICE;
pub const TOKEN_TRANSPORT_MESSAGE: &str = "Tokens are only sent over HTTPS or to localhost.";

const LOOPBACK_HOSTS: &[&str] = &["localhost", "127.0.0.1", "[::1]", "::1"];
const STRIPPED_KEYS: &[&str] = &["token", "relaySecrets", "relay_secrets"];

/// A bearer token. Its `Debug` implementation never prints the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// Non-secret metadata for a server entry in `servers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub has_token: bool,
    pub remember_token: bool,
    /// Preserves unknown fields (including relay routing metadata) across load/save.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Server {
    fn default() -> Self {
        Self::local()
    }
}

impl Server {
    pub fn local() -> Self {
        Self {
            id: DEFAULT_SERVER_ID.into(),
            name: DEFAULT_SERVER_NAME.into(),
            base_url: DEFAULT_SERVER_URL.into(),
            has_token: false,
            remember_token: false,
            extra: BTreeMap::new(),
        }
    }

    pub fn is_relay(&self) -> bool {
        self.extra.get("kind").and_then(Value::as_str) == Some("relay")
    }

    /// Non-secret relay routing info stored under `extra["relay"]`, if this is a relay entry.
    pub fn relay_info(&self) -> Option<super::relay::RelayInfo> {
        if !self.is_relay() {
            return None;
        }
        let val = self.extra.get("relay")?;
        serde_json::from_value(val.clone()).ok()
    }

    fn strip_secrets(&mut self) {
        for key in STRIPPED_KEYS {
            self.extra.remove(*key);
        }
    }
}

/// Display base URL of a relay entry: `<relayUrl>/v1/connect/<machineId>`.
pub fn relay_base_url(relay_url: &str, machine_id: &str) -> String {
    format!(
        "{}/v1/connect/{machine_id}",
        relay_url.trim_end_matches('/')
    )
}

/// Human-readable relay address: `via relay · <relay host>`.
pub fn relay_display_address(relay_url: &str) -> String {
    let host = url::Url::parse(relay_url.trim())
        .ok()
        .and_then(|u| {
            let h = u.host_str()?.to_owned();
            Some(match u.port() {
                Some(p) => format!("{h}:{p}"),
                None => h,
            })
        })
        .unwrap_or_else(|| relay_url.to_owned());
    format!("via relay · {host}")
}

/// Editable fields for adding or updating a server. `Debug` redacts `token`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ServerDraft {
    pub name: String,
    pub base_url: String,
    pub token: Option<String>,
    pub remember_token: bool,
}

impl fmt::Debug for ServerDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = self.token.as_ref().map(|_| "<redacted>");
        f.debug_struct("ServerDraft")
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("token", &token)
            .field("remember_token", &self.remember_token)
            .finish()
    }
}

/// The persisted contents of `servers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerList {
    pub selected: Option<String>,
    pub servers: Vec<Server>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for ServerList {
    fn default() -> Self {
        let local = Server::local();
        Self {
            selected: Some(local.id.clone()),
            servers: vec![local],
            extra: BTreeMap::new(),
        }
    }
}

impl ServerList {
    pub fn selected_server(&self) -> Option<&Server> {
        if let Some(id) = self.selected.as_deref()
            && let Some(s) = self.servers.iter().find(|s| s.id == id)
        {
            return Some(s);
        }
        self.servers.first()
    }

    pub fn select(&mut self, id: &str) -> bool {
        if self.servers.iter().any(|s| s.id == id) {
            self.selected = Some(id.to_owned());
            true
        } else {
            false
        }
    }

    pub fn add(&mut self, draft: &ServerDraft, id: String) -> &Server {
        let server = from_draft(id, draft);
        self.servers.push(server);
        if self.selected.is_none() {
            self.selected = self.servers.first().map(|s| s.id.clone());
        }
        self.servers.last().expect("just pushed")
    }

    pub fn update(&mut self, id: &str, draft: &ServerDraft) -> bool {
        let Some(server) = self.servers.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        if server.is_relay() {
            let name = draft.name.trim();
            if !name.is_empty() {
                server.name = name.to_owned();
            }
            return true;
        }
        let prev_has_token = server.has_token;
        let prev_url = server.base_url.clone();
        let extra = std::mem::take(&mut server.extra);
        let next = from_draft(id.to_owned(), draft);
        let origin_same = same_origin(&prev_url, &next.base_url);
        *server = next;
        if draft.token.is_none() && origin_same {
            server.has_token = prev_has_token;
        }
        server.extra = extra;
        server.strip_secrets();
        true
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.servers.len();
        self.servers.retain(|s| s.id != id);
        let removed = self.servers.len() != before;
        if removed && self.selected.as_deref() == Some(id) {
            self.selected = self.servers.first().map(|s| s.id.clone());
        }
        removed
    }

    /// Adds a freshly paired relay server, or replaces the entry for the same machine on the same
    /// relay (re-pairing keeps the id and list position). Returns the entry's server id.
    pub fn upsert_relay(
        &mut self,
        machine_name: &str,
        info: super::relay::RelayInfo,
        id: String,
    ) -> String {
        let clean = machine_name.trim();
        let display_name = if clean.is_empty() {
            "mahcode machine (via relay)".to_owned()
        } else {
            format!("{clean} (via relay)")
        };
        let base_url = relay_base_url(&info.relay_url, &info.machine_id);
        let mut extra = BTreeMap::new();
        extra.insert("kind".to_owned(), Value::String("relay".to_owned()));
        if let Ok(relay_val) = serde_json::to_value(&info) {
            extra.insert("relay".to_owned(), relay_val);
        }
        let existing_idx = self.servers.iter().position(|s| {
            s.relay_info()
                .is_some_and(|r| r.machine_id == info.machine_id && r.relay_url == info.relay_url)
        });
        let final_id = existing_idx
            .map(|i| self.servers[i].id.clone())
            .unwrap_or(id);
        let entry = Server {
            id: final_id.clone(),
            name: display_name,
            base_url,
            has_token: true,
            remember_token: true,
            extra,
        };
        if let Some(idx) = existing_idx {
            self.servers[idx] = entry;
        } else {
            self.servers.push(entry);
        }
        if self.selected.is_none() {
            self.selected = Some(final_id.clone());
        }
        final_id
    }

    fn strip_secrets(&mut self) {
        for s in &mut self.servers {
            s.strip_secrets();
        }
    }
}

fn from_draft(id: String, draft: &ServerDraft) -> Server {
    let has_token = draft.token.as_deref().is_some_and(|t| !t.trim().is_empty());
    Server {
        id,
        name: draft.name.trim().to_owned(),
        base_url: normalize_base_url(&draft.base_url),
        has_token,
        remember_token: draft.remember_token,
        extra: BTreeMap::new(),
    }
}

/// Returns the default `servers.json` path beside the other state files.
pub fn path() -> Option<PathBuf> {
    Some(store::state_dir()?.join(SERVERS_FILE))
}

/// Loads `servers.json`. If missing, returns the single `Local` entry. If it can't be read, preserves the
/// file as `servers.json.broken` and returns the single `Local` entry.
pub fn load(path: &Path) -> ServerList {
    let parsed: std::io::Result<ServerList> = match std::fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(Into::into),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ServerList::default(),
        Err(e) => Err(e),
    };
    match parsed {
        Ok(mut list) => {
            if list.servers.is_empty() {
                return ServerList::default();
            }
            if list
                .selected
                .as_deref()
                .is_none_or(|id| !list.servers.iter().any(|s| s.id == id))
            {
                list.selected = list.servers.first().map(|s| s.id.clone());
            }
            list.strip_secrets();
            list
        }
        Err(_) => {
            let broken = path.with_file_name(SERVERS_BROKEN_FILE);
            let _ = std::fs::rename(path, broken);
            ServerList::default()
        }
    }
}

/// Writes `servers.json` atomically with mode 0600, stripping any secret fields first.
pub fn save(path: &Path, list: &ServerList) -> std::io::Result<()> {
    let mut clean = list.clone();
    clean.strip_secrets();
    let bytes = serde_json::to_vec_pretty(&clean)?;
    store::write_atomic(path, &bytes)
}

/// Trim, default the scheme to `http`, and strip trailing slashes.
pub fn normalize_base_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let with_scheme = if has_scheme(trimmed) {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    };
    with_scheme.trim_end_matches('/').to_owned()
}

fn has_scheme(s: &str) -> bool {
    let Some(pos) = s.find("://") else {
        return false;
    };
    let mut chars = s[..pos].chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

pub fn is_loopback_host(hostname: &str) -> bool {
    let lower = hostname.to_ascii_lowercase();
    LOOPBACK_HOSTS.contains(&lower.as_str())
}

/// Display label for an ephemeral `--url` / `MAHCODE_URL` server: its authority (host and port).
pub fn host_label(url: &str) -> String {
    url.parse::<ureq::http::Uri>()
        .ok()
        .and_then(|u| u.authority().map(|a| a.as_str().to_owned()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| url.to_owned())
}

/// True when two URLs share the same scheme, host (case-insensitive), and effective port.
pub fn same_origin(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Option<(String, String, u16)> {
        let uri = normalize_base_url(s).parse::<ureq::http::Uri>().ok()?;
        let scheme = uri.scheme_str()?.to_ascii_lowercase();
        let host = uri.host()?.to_ascii_lowercase();
        let port = uri.port_u16().unwrap_or(match scheme.as_str() {
            "https" | "wss" => 443,
            _ => 80,
        });
        Some((scheme, host, port))
    };
    matches!((parse(a), parse(b)), (Some(x), Some(y)) if x == y)
}

/// True when `base_url` uses a transport allowed to carry a bearer token: HTTPS/WSS to any host,
/// or HTTP/WS to loopback (`localhost`, `127.0.0.1`, `::1`).
pub fn can_send_token(base_url: &str) -> bool {
    let Ok(uri) = base_url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let Some(scheme) = uri.scheme_str() else {
        return false;
    };
    let Some(host) = uri.host() else {
        return false;
    };
    if host.is_empty() {
        return false;
    }
    if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("wss") {
        return true;
    }
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("ws") {
        return is_loopback_host(host);
    }
    false
}

/// Validation message for a draft, or `None` when acceptable.
pub fn validate_draft(draft: &ServerDraft) -> Option<&'static str> {
    if draft.name.trim().is_empty() {
        return Some("Name is required.");
    }
    let url = normalize_base_url(&draft.base_url);
    if url.is_empty() {
        return Some("Base URL is required.");
    }
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return Some("Base URL is not a valid URL.");
    };
    let Some(scheme) = uri.scheme_str() else {
        return Some("Base URL is not a valid URL.");
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Some("Base URL must use http or https.");
    }
    if uri.host().is_none_or(str::is_empty) {
        return Some("Base URL is not a valid URL.");
    }
    let has_token = draft.token.as_deref().is_some_and(|t| !t.trim().is_empty());
    if has_token && !can_send_token(&url) {
        return Some(TOKEN_TRANSPORT_MESSAGE);
    }
    None
}

/// Per-server token storage, keyed by server id.
pub trait TokenVault: Send + Sync {
    fn read(&self, server_id: &str) -> Result<Option<Token>, String>;
    fn write(&self, server_id: &str, token: &Token) -> Result<(), String>;
    fn delete(&self, server_id: &str) -> Result<(), String>;
}

/// Platform credential store backed by `rune::credentials`.
pub struct KeychainVault {
    service: Cow<'static, str>,
    credentials: rune::credentials::Credentials,
}

impl KeychainVault {
    pub fn system() -> Self {
        Self {
            service: super::app_id::keychain_service(),
            credentials: rune::credentials::Credentials::system(),
        }
    }

    pub fn from_credentials(
        service: impl Into<Cow<'static, str>>,
        credentials: rune::credentials::Credentials,
    ) -> Self {
        Self {
            service: service.into(),
            credentials,
        }
    }
}

impl fmt::Debug for KeychainVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeychainVault")
            .field("service", &self.service)
            .finish()
    }
}

impl TokenVault for KeychainVault {
    fn read(&self, server_id: &str) -> Result<Option<Token>, String> {
        let cred = self
            .credentials
            .read_account(&self.service, server_id)
            .map_err(|e| e.to_string())?;
        match cred {
            Some(c) => {
                let s = String::from_utf8(c.secret().to_vec())
                    .map_err(|_| "stored token is not valid UTF-8".to_owned())?;
                Ok(Some(Token::new(s)))
            }
            None => Ok(None),
        }
    }

    fn write(&self, server_id: &str, token: &Token) -> Result<(), String> {
        self.credentials
            .write_account(&self.service, server_id, token.expose().as_bytes())
            .map_err(|e| e.to_string())
    }

    fn delete(&self, server_id: &str) -> Result<(), String> {
        self.credentials
            .delete_account(&self.service, server_id)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// In-memory token vault for tests and headless sessions.
#[derive(Default)]
pub struct MemoryVault {
    inner: Mutex<HashMap<String, Token>>,
}

impl MemoryVault {
    pub fn new() -> Self {
        Self::default()
    }
}

impl fmt::Debug for MemoryVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.inner.lock().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("MemoryVault")
            .field("entries", &count)
            .finish()
    }
}

impl TokenVault for MemoryVault {
    fn read(&self, server_id: &str) -> Result<Option<Token>, String> {
        Ok(self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(server_id)
            .cloned())
    }

    fn write(&self, server_id: &str, token: &Token) -> Result<(), String> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(server_id.to_owned(), token.clone());
        Ok(())
    }

    fn delete(&self, server_id: &str) -> Result<(), String> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(server_id);
        Ok(())
    }
}

/// Stores a server's token according to `remember`. When `remember` is false, the token is kept
/// in `session` only and any previously stored vault entry is deleted.
pub fn store_token(
    vault: &dyn TokenVault,
    session: &mut HashMap<String, Token>,
    server_id: &str,
    token: Option<Token>,
    remember: bool,
) -> Result<(), String> {
    match token {
        Some(t) if !t.expose().trim().is_empty() => {
            let trimmed = Token::new(t.expose().trim().to_owned());
            if remember {
                vault.write(server_id, &trimmed)?;
            } else {
                vault.delete(server_id)?;
            }
            session.insert(server_id.to_owned(), trimmed);
            Ok(())
        }
        _ => {
            session.remove(server_id);
            vault.delete(server_id)
        }
    }
}

/// Looks up the active token for `server` from memory first, then the vault if remembered.
pub fn resolve_token(
    vault: &dyn TokenVault,
    session: &HashMap<String, Token>,
    server: &Server,
) -> Result<Option<Token>, String> {
    if let Some(t) = session.get(&server.id) {
        return Ok(Some(t.clone()));
    }
    if server.has_token && server.remember_token {
        return vault.read(&server.id);
    }
    Ok(None)
}
