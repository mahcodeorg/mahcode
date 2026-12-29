//! Adding, editing, removing, and connecting to saved servers without blocking the UI thread.
//!
//! All reads, writes, and deletes against [`TokenVault`] run on a dedicated worker thread so a
//! slow or locked system keychain can never freeze the window. Tokens are never logged or printed
//! in `Debug` output or error messages.

use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use super::{State, SwitchOutcome};
use crate::connection::Updater;
use crate::model::api::Client;
use crate::model::auth::{AuthGate, RELAY_REVOKED_MESSAGE};
use crate::model::relay::{RelayChannel, RelaySecrets};
use crate::model::servers::{self, Server, ServerDraft, Token, TokenVault};

pub const TOKEN_KEYCHAIN_SAVE_ERROR: &str =
    "Couldn't save the token in the system keychain. It is kept until the app closes.";
pub const TOKEN_NOT_REMEMBERED: &str =
    "This token is not remembered on this device. Enter it again to connect.";
pub const RELAY_NOT_REMEMBERED: &str =
    "This device isn't paired with that computer any more. Pair again.";

pub fn token_read_error(err: &str) -> String {
    format!("Couldn't read the token from the system keychain: {err}")
}

/// How an edit treats a server's bearer token.
#[derive(Clone, PartialEq, Eq)]
pub enum TokenEdit {
    /// Leave the stored token untouched (unless the origin changed, which forces `Clear`).
    Keep,
    /// Replace the stored token with a new value.
    Set(Token),
    /// Remove the stored token from memory and the vault.
    Clear,
}

impl fmt::Debug for TokenEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenEdit::Keep => f.write_str("TokenEdit::Keep"),
            TokenEdit::Set(_) => f.write_str("TokenEdit::Set(<redacted>)"),
            TokenEdit::Clear => f.write_str("TokenEdit::Clear"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddServerOutcome {
    Added { id: String },
    Invalid(&'static str),
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateServerOutcome {
    /// `token_cleared` is true when an origin change turned `TokenEdit::Keep` into `Clear`.
    Updated {
        token_cleared: bool,
    },
    NotFound,
    Invalid(&'static str),
    Error(String),
}

enum VaultCommand {
    Write { server_id: String, token: Token },
    Delete { server_id: String },
    ReadForConnect { seq: u64, server_id: String },
    ReadForActive { generation: u64, server_id: String },
    ReadForProbe { server_id: String },
    Stop,
}

/// Dedicated background thread owning the [`TokenVault`].
pub struct VaultWorker {
    tx: Sender<VaultCommand>,
}

impl VaultWorker {
    pub fn start(vault: Arc<dyn TokenVault>, updater: Updater) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("mahcode-vault".into())
            .spawn(move || run_vault(vault, rx, updater));
        Self { tx }
    }

    pub(super) fn write(&self, server_id: String, token: Token) {
        let _ = self.tx.send(VaultCommand::Write { server_id, token });
    }

    fn delete(&self, server_id: String) {
        let _ = self.tx.send(VaultCommand::Delete { server_id });
    }

    fn read_for_connect(&self, seq: u64, server_id: String) {
        let _ = self
            .tx
            .send(VaultCommand::ReadForConnect { seq, server_id });
    }
}

impl Drop for VaultWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(VaultCommand::Stop);
    }
}

fn run_vault(vault: Arc<dyn TokenVault>, rx: Receiver<VaultCommand>, updater: Updater) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            VaultCommand::Write { server_id, token } => {
                if vault.write(&server_id, &token).is_err() {
                    let id = server_id;
                    updater.update(move |state, _| {
                        state.server_error = Some((id, TOKEN_KEYCHAIN_SAVE_ERROR.to_owned()));
                    });
                }
            }
            VaultCommand::Delete { server_id } => {
                if let Err(err) = vault.delete(&server_id) {
                    let id = server_id;
                    let msg = format!("Couldn't remove the token from the system keychain: {err}");
                    updater.update(move |state, _| {
                        state.server_error = Some((id, msg));
                    });
                }
            }
            VaultCommand::ReadForConnect { seq, server_id } => {
                let result = vault.read(&server_id);
                updater.update(move |state, _| {
                    if state.connect_seq != seq {
                        return;
                    }
                    state.connecting_to = None;
                    match result {
                        Ok(Some(token)) => {
                            state.remember_for_now(&server_id, token);
                            state.finish_connect(&server_id);
                        }
                        Ok(None) => {
                            let is_relay = state
                                .servers
                                .servers
                                .iter()
                                .find(|s| s.id == server_id)
                                .is_some_and(Server::is_relay);
                            let msg = if is_relay {
                                RELAY_NOT_REMEMBERED
                            } else {
                                TOKEN_NOT_REMEMBERED
                            };
                            state.server_error = Some((server_id, msg.to_owned()));
                        }
                        Err(err) => {
                            state.server_error = Some((server_id, token_read_error(&err)));
                        }
                    }
                });
            }
            VaultCommand::ReadForActive {
                generation,
                server_id,
            } => {
                let result = vault.read(&server_id);
                updater.update(move |state, _| {
                    if state.generation != generation {
                        return;
                    }
                    let message = match result {
                        Ok(Some(token)) => {
                            state.remember_for_now(&server_id, token);
                            state.reconnect();
                            return;
                        }
                        Ok(None) => {
                            let is_relay = state
                                .servers
                                .servers
                                .iter()
                                .find(|s| s.id == server_id)
                                .is_some_and(Server::is_relay);
                            if is_relay {
                                RELAY_NOT_REMEMBERED.to_owned()
                            } else {
                                TOKEN_NOT_REMEMBERED.to_owned()
                            }
                        }
                        Err(err) => token_read_error(&err),
                    };
                    state.server_error = Some((server_id, message));
                    if let Some(connection) = &state.connection {
                        connection.reject_token();
                    }
                });
            }
            VaultCommand::ReadForProbe { server_id } => {
                // Without its token the server just keeps its grey dot.
                if let Ok(Some(token)) = vault.read(&server_id) {
                    updater.update(move |state, _| {
                        state.remember_for_now(&server_id, token);
                        state.sync_probes();
                    });
                }
            }
            VaultCommand::Stop => return,
        }
    }
}

impl State {
    /// Replaces the token vault and resets the background vault worker.
    pub fn set_token_vault(&mut self, vault: Arc<dyn TokenVault>) {
        self.token_vault = vault;
        self.vault_worker = None;
    }

    pub(super) fn ensure_vault_worker(&mut self) -> Option<&VaultWorker> {
        if self.vault_worker.is_none()
            && let Some(updater) = self.updater.clone()
        {
            self.vault_worker = Some(VaultWorker::start(Arc::clone(&self.token_vault), updater));
        }
        self.vault_worker.as_ref()
    }

    /// The token as read from the keychain, unless the server got another one or none meanwhile.
    fn remember_for_now(&mut self, id: &str, token: Token) {
        if self
            .servers
            .servers
            .iter()
            .any(|s| s.id == id && s.has_token)
        {
            self.session_tokens.entry(id.to_owned()).or_insert(token);
        }
    }

    /// Whether the token has to come from the keychain first.
    fn token_in_vault(&self, server: &Server) -> bool {
        server.has_token && server.remember_token && !self.session_tokens.contains_key(&server.id)
    }

    /// The client for `server`. While its token is missing nothing goes out: the daemon would
    /// count the request as a failed login. [`fetch_active_token`](Self::fetch_active_token)
    /// must follow once the connection runs.
    pub fn client_for(&self, server: &Server) -> Client {
        if server.is_relay() {
            let base = &server.base_url;
            let Some(token) = self.session_tokens.get(&server.id) else {
                let gate = Arc::new(AuthGate::held_for_relay());
                return Client::relay_held(base, gate);
            };
            let (Some(info), Ok(secrets)) = (server.relay_info(), RelaySecrets::from_token(token))
            else {
                let gate = Arc::new(AuthGate::for_relay());
                gate.reject();
                return Client::relay_held(base, gate);
            };
            let gate = Arc::new(AuthGate::for_relay());
            let channel = RelayChannel::start(info, secrets, Arc::clone(&gate), None);
            return Client::through_relay(base, channel, gate);
        }
        let token = self.session_tokens.get(&server.id).cloned();
        let gate = if server.has_token && token.is_none() {
            AuthGate::held()
        } else {
            AuthGate::new()
        };
        Client::with_token_and_gate(&server.base_url, token, Arc::new(gate))
    }

    /// Gets the connected server's token from the keychain, off the UI thread, and reconnects.
    pub fn fetch_active_token(&mut self, server: &Server) {
        if server.is_relay()
            && let Some(token) = self.session_tokens.get(&server.id)
            && (server.relay_info().is_none() || RelaySecrets::from_token(token).is_err())
        {
            self.server_error = Some((server.id.clone(), RELAY_REVOKED_MESSAGE.to_owned()));
            if let Some(connection) = &self.connection {
                connection.reject_token();
            }
            return;
        }
        if !server.has_token || self.session_tokens.contains_key(&server.id) {
            return;
        }
        let generation = self.generation;
        if self.token_in_vault(server)
            && let Some(worker) = self.ensure_vault_worker()
        {
            let _ = worker.tx.send(VaultCommand::ReadForActive {
                generation,
                server_id: server.id.clone(),
            });
            return;
        }
        let msg = if server.is_relay() {
            RELAY_NOT_REMEMBERED
        } else {
            TOKEN_NOT_REMEMBERED
        };
        self.server_error = Some((server.id.clone(), msg.to_owned()));
        if let Some(connection) = &self.connection {
            connection.reject_token();
        }
    }

    /// Reads the saved tokens of the other servers, so their dots can say whether they answer.
    pub fn load_probe_tokens(&mut self) {
        let ids: Vec<String> = self
            .servers
            .servers
            .iter()
            .filter(|s| !s.is_relay() && self.active_server_id.as_ref() != Some(&s.id))
            .filter(|s| self.token_in_vault(s))
            .map(|s| s.id.clone())
            .collect();
        for server_id in ids {
            if let Some(worker) = self.ensure_vault_worker() {
                let _ = worker.tx.send(VaultCommand::ReadForProbe { server_id });
            }
        }
    }

    pub(super) fn finish_connect(&mut self, id: &str) {
        if let SwitchOutcome::PendingAttachments { count } = self.switch_server(id) {
            self.confirm_switch = Some((id.to_owned(), count));
        }
    }

    /// The person agreed to drop the attachments.
    pub fn confirm_pending_switch(&mut self) {
        if let Some((id, _)) = self.confirm_switch.take() {
            self.switch_server_anyway(&id);
        }
    }

    fn clear_server_error_for(&mut self, id: &str) {
        if self
            .server_error
            .as_ref()
            .is_some_and(|(err_id, _)| err_id == id)
        {
            self.server_error = None;
        }
    }

    /// Adds a new saved server, writes `servers.json`, and saves the token off the UI thread.
    pub fn add_server(&mut self, draft: ServerDraft) -> AddServerOutcome {
        if let Some(msg) = servers::validate_draft(&draft) {
            self.server_error = Some((String::new(), msg.to_owned()));
            return AddServerOutcome::Invalid(msg);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let snapshot = self.servers.clone();
        self.servers.add(&draft, id.clone());
        if let Some(path) = self.servers_path.clone()
            && let Err(err) = servers::save(&path, &self.servers)
        {
            self.servers = snapshot;
            let msg = format!("Couldn't save servers: {err}");
            self.server_error = Some((id, msg.clone()));
            return AddServerOutcome::Error(msg);
        }
        self.clear_server_error_for("");
        if let Some(raw) = draft.token.as_deref() {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let token = Token::new(trimmed.to_owned());
                self.session_tokens.insert(id.clone(), token.clone());
                if draft.remember_token {
                    if let Some(worker) = self.ensure_vault_worker() {
                        worker.write(id.clone(), token);
                    }
                } else if let Some(worker) = self.ensure_vault_worker() {
                    worker.delete(id.clone());
                }
            }
        }
        self.sync_probes();
        AddServerOutcome::Added { id }
    }

    /// Updates a saved server, preserving an untouched token unless its origin changed.
    pub fn update_server(
        &mut self,
        id: &str,
        draft: ServerDraft,
        token_edit: TokenEdit,
    ) -> UpdateServerOutcome {
        let Some(existing) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return UpdateServerOutcome::NotFound;
        };
        let is_relay = existing.is_relay();
        let normalized_url = if is_relay {
            existing.base_url.clone()
        } else {
            servers::normalize_base_url(&draft.base_url)
        };
        let origin_changed =
            !is_relay && !servers::same_origin(&existing.base_url, &normalized_url);
        let (effective_edit, token_cleared) = match token_edit {
            TokenEdit::Keep if origin_changed && existing.has_token => (TokenEdit::Clear, true),
            TokenEdit::Keep if origin_changed => (TokenEdit::Clear, false),
            other => (other, false),
        };

        if !is_relay {
            let token_for_validation = match &effective_edit {
                TokenEdit::Set(t) => Some(t.expose().to_owned()),
                TokenEdit::Keep | TokenEdit::Clear => None,
            };
            let check_draft = ServerDraft {
                name: draft.name.clone(),
                base_url: draft.base_url.clone(),
                token: token_for_validation,
                remember_token: draft.remember_token,
            };
            if let Some(msg) = servers::validate_draft(&check_draft) {
                self.server_error = Some((id.to_owned(), msg.to_owned()));
                return UpdateServerOutcome::Invalid(msg);
            }
        } else if draft.name.trim().is_empty() {
            let msg = "Name is required.";
            self.server_error = Some((id.to_owned(), msg.to_owned()));
            return UpdateServerOutcome::Invalid(msg);
        }

        let token_changed = matches!(effective_edit, TokenEdit::Set(_) | TokenEdit::Clear);
        let address_changed = !is_relay && existing.base_url != normalized_url;
        let new_has_token = match &effective_edit {
            TokenEdit::Keep => existing.has_token,
            TokenEdit::Set(t) => !t.expose().trim().is_empty(),
            TokenEdit::Clear => false,
        };

        let snapshot = self.servers.clone();
        if let Some(server) = self.servers.servers.iter_mut().find(|s| s.id == id) {
            server.name = draft.name.trim().to_owned();
            if !is_relay {
                server.base_url = normalized_url;
                server.has_token = new_has_token;
                server.remember_token = draft.remember_token;
            }
        }

        if let Some(path) = self.servers_path.clone()
            && let Err(err) = servers::save(&path, &self.servers)
        {
            self.servers = snapshot;
            let msg = format!("Couldn't save servers: {err}");
            self.server_error = Some((id.to_owned(), msg.clone()));
            return UpdateServerOutcome::Error(msg);
        }

        self.clear_server_error_for(id);

        if !is_relay {
            match effective_edit {
                TokenEdit::Set(token) => {
                    let trimmed = token.expose().trim().to_owned();
                    if trimmed.is_empty() {
                        self.session_tokens.remove(id);
                        if let Some(worker) = self.ensure_vault_worker() {
                            worker.delete(id.to_owned());
                        }
                    } else {
                        let tok = Token::new(trimmed);
                        self.session_tokens.insert(id.to_owned(), tok.clone());
                        if draft.remember_token {
                            if let Some(worker) = self.ensure_vault_worker() {
                                worker.write(id.to_owned(), tok);
                            }
                        } else if let Some(worker) = self.ensure_vault_worker() {
                            worker.delete(id.to_owned());
                        }
                    }
                }
                TokenEdit::Clear => {
                    self.session_tokens.remove(id);
                    if let Some(worker) = self.ensure_vault_worker() {
                        worker.delete(id.to_owned());
                    }
                }
                TokenEdit::Keep => {
                    if existing.remember_token && !draft.remember_token {
                        if let Some(worker) = self.ensure_vault_worker() {
                            worker.delete(id.to_owned());
                        }
                    } else if !existing.remember_token
                        && draft.remember_token
                        && let Some(tok) = self.session_tokens.get(id).cloned()
                        && let Some(worker) = self.ensure_vault_worker()
                    {
                        worker.write(id.to_owned(), tok);
                    }
                }
            }
        }

        if self.active_server_id.as_deref() == Some(id) {
            if address_changed {
                if let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() {
                    self.open_server(&server, false);
                }
            } else if token_changed {
                self.reconnect();
            } else {
                self.source_name = draft.name.trim().to_owned();
            }
        } else {
            self.sync_probes();
        }

        UpdateServerOutcome::Updated { token_cleared }
    }

    /// Removes a saved server and deletes its token. Refuses to remove the last remaining server.
    /// Removing the connected server switches to the first remaining one.
    pub fn remove_server(&mut self, id: &str) -> bool {
        if self.servers.servers.len() <= 1 {
            return false;
        }
        if !self.servers.servers.iter().any(|s| s.id == id) {
            return false;
        }
        let was_active = self.active_server_id.as_deref() == Some(id);
        let next = self
            .servers
            .servers
            .iter()
            .find(|s| s.id != id)
            .map(|s| s.id.clone());
        if was_active && next.is_none() {
            return false;
        }
        let snapshot = self.servers.clone();
        self.servers.remove(id);
        if let Some(path) = self.servers_path.clone()
            && let Err(err) = servers::save(&path, &self.servers)
        {
            self.servers = snapshot;
            self.server_error = Some((id.to_owned(), format!("Couldn't save servers: {err}")));
            return false;
        }
        self.clear_server_error_for(id);
        self.session_tokens.remove(id);
        self.probes.remove(id);
        if self.connecting_to.as_deref() == Some(id) {
            self.connecting_to = None;
            self.connect_seq = self.connect_seq.wrapping_add(1);
        }
        if let Some(worker) = self.ensure_vault_worker() {
            worker.delete(id.to_owned());
        }
        if was_active {
            if let Some(next_id) = next {
                self.switch_server_anyway(&next_id);
            }
        } else {
            self.sync_probes();
        }
        true
    }

    /// Connects to a saved server, loading a remembered token from the vault worker thread so
    /// the UI thread never blocks. A newer call supersedes any in-flight read.
    pub fn connect_to(&mut self, id: &str) {
        let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if self.active_server_id.as_deref() == Some(id) {
            return;
        }
        self.confirm_switch = None;
        self.connect_seq = self.connect_seq.wrapping_add(1);
        let seq = self.connect_seq;
        self.clear_server_error_for(id);

        if !server.has_token || self.session_tokens.contains_key(id) {
            self.connecting_to = None;
            self.finish_connect(id);
            return;
        }
        if !server.remember_token {
            self.connecting_to = None;
            let msg = if server.is_relay() {
                RELAY_NOT_REMEMBERED
            } else {
                TOKEN_NOT_REMEMBERED
            };
            self.server_error = Some((id.to_owned(), msg.to_owned()));
            return;
        }
        self.connecting_to = Some(id.to_owned());
        if let Some(worker) = self.ensure_vault_worker() {
            worker.read_for_connect(seq, id.to_owned());
        }
    }
}
