//! Keeps each daemon's device list in step with what the person chose on this
//! device: registers where notifications are on (once per app start, and again
//! when the token or a choice changes), deletes where they were turned off or
//! the server was removed, and tries an unreachable server again later.
//!
//! A port of the web app's push controller. All calls block: it lives on the
//! [`super::worker`] thread.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::api::{self, PushError, Registration};
use super::{
    OLD_SERVER_MESSAGE, PUSH_KINDS, PushInfo, PushKind, PushNative, PushPermission, PushStore,
    PushTarget, PushView, Removal, RowMatch, ServerAnswer, ServerPrefs, TOKEN_SUFFIX_LENGTH,
    test_message,
};
use crate::model::api::Client;
use crate::model::overview::types::Session;
use crate::model::servers::{Server, Token, TokenVault};

const RETRY_SECS: [u64; 4] = [30, 120, 600, 1800];
/// How long the credentials of a removed, unreachable server are kept.
const REMOVAL_TTL_MS: i64 = 30 * 24 * 3_600_000;
const PLATFORM: &str = "apns";

/// A saved server as the app knows it now.
#[derive(Clone)]
pub struct Target {
    pub server: Server,
    /// The token held in memory; a remembered one is otherwise read from the vault.
    pub token: Option<Token>,
    /// The connected server's own client: a second relay channel is not opened.
    pub live: Option<Client>,
}

fn vault_id(server_id: &str) -> String {
    format!("push.{server_id}")
}

fn needs_secret(server: &Server) -> bool {
    server.has_token || server.is_relay()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn suffix(token: &str) -> String {
    token[token.len().saturating_sub(TOKEN_SUFFIX_LENGTH)..].to_owned()
}

/// What has to be deleted on `server`, when its switch may have left rows there:
/// the known one, and one a later registration may have made before its answer
/// was lost (a new token makes a new row).
fn removals_of(server: &Server, prefs: &ServerPrefs, forgotten: bool) -> Vec<Removal> {
    let base = Removal {
        server: server.clone(),
        device_id: None,
        row: None,
        forgotten,
        since: now_ms(),
    };
    let known = prefs.device_id.clone().map(|id| Removal {
        device_id: Some(id),
        ..base.clone()
    });
    let lost = prefs.unanswered.clone().map(|row| Removal {
        row: Some(row),
        ..base
    });
    known.into_iter().chain(lost).collect()
}

/// What is sent for one server.
#[derive(Clone, PartialEq)]
struct Choices {
    include_title: bool,
    kinds: Vec<PushKind>,
}

pub struct Controller {
    native: Arc<dyn PushNative>,
    vault: Arc<dyn TokenVault>,
    path: Option<PathBuf>,
    store: PushStore,
    targets: Vec<Target>,
    /// The saved server list has arrived: before that nothing is known about anyone.
    listed: bool,
    token: Option<String>,
    info: Option<PushInfo>,
    permission: PushPermission,
    errors: BTreeMap<String, String>,
    token_error: Option<String>,
    answers: BTreeMap<String, ServerAnswer>,
    notice: Option<(String, String, bool)>,
    /// Server id to what was last registered there during this run.
    sent: HashMap<String, String>,
    /// Only the timer's own tries lengthen the wait, not those a person causes.
    attempt: usize,
    /// Another pass is wanted right after this one.
    again: bool,
}

impl Controller {
    pub fn new(
        native: Arc<dyn PushNative>,
        vault: Arc<dyn TokenVault>,
        path: Option<PathBuf>,
    ) -> Self {
        let store = path.as_deref().map(PushStore::load).unwrap_or_default();
        Self {
            native,
            vault,
            path,
            store,
            targets: Vec::new(),
            listed: false,
            token: None,
            info: None,
            permission: PushPermission::Prompt,
            errors: BTreeMap::new(),
            token_error: None,
            answers: BTreeMap::new(),
            notice: None,
            sent: HashMap::new(),
            attempt: 0,
            again: false,
        }
    }

    pub fn view(&self) -> PushView {
        PushView {
            info: self.info.clone(),
            permission: self.permission,
            prefs: self.store.servers.clone(),
            errors: self.errors.clone(),
            token_error: self.token_error.clone(),
            answers: self.answers.clone(),
            notice: self.notice.clone(),
        }
    }

    pub fn store(&self) -> &PushStore {
        &self.store
    }

    fn save(&self) {
        if let Some(path) = &self.path {
            self.store.save(path);
        }
    }

    /// Re-reads build support and the system permission; never asks for it.
    pub fn refresh(&mut self) {
        let info = self.native.info();
        self.permission = if info.configured {
            self.native.permission()
        } else {
            PushPermission::Prompt
        };
        self.info = Some(info);
    }

    fn configured(&self) -> Option<PushInfo> {
        self.info.clone().filter(|i| i.configured)
    }

    /// The loaded server list, at app start and whenever it changes.
    pub fn set_targets(&mut self, targets: Vec<Target>) {
        self.targets = targets;
        if !self.listed {
            self.listed = true;
            self.refresh();
        }
    }

    pub fn set_token(&mut self, token: Result<String, String>) {
        match token {
            Ok(token) if !token.is_empty() => {
                self.token = Some(token);
                self.token_error = None;
            }
            Ok(_) => self.token_error = Some("The system gave no device token.".to_owned()),
            Err(message) => self.token_error = Some(message),
        }
    }

    fn prefs_mut(&mut self, server_id: &str) -> &mut ServerPrefs {
        self.store.servers.entry(server_id.to_owned()).or_default()
    }

    fn request_native(&mut self) {
        if !self.store.token_requested {
            self.store.token_requested = true;
            self.save();
        }
        self.native.register();
    }

    /// The main switch turned on: the only place the system is asked.
    pub fn enable(&mut self, server_id: &str) {
        self.notice = None;
        self.refresh();
        if self.configured().is_none() {
            return;
        }
        if self.permission != PushPermission::Granted {
            self.permission = self.native.request_permission();
            if self.permission != PushPermission::Granted {
                return;
            }
        }
        self.errors.remove(server_id);
        self.sent.remove(server_id);
        // The row an unfinished deletion was looking for is about to be this one.
        self.store
            .removals
            .retain(|r| r.device_id.is_some() || r.server.id != server_id);
        self.prefs_mut(server_id).enabled = true;
        self.save();
        self.token_error = None;
        if self.token.is_none() {
            self.request_native();
        }
    }

    pub fn disable(&mut self, server_id: &str) {
        self.notice = None;
        self.sent.remove(server_id);
        self.errors.remove(server_id);
        let server = self.target(server_id).map(|t| t.server.clone());
        if let Some(prefs) = self.store.servers.get_mut(server_id) {
            if let Some(server) = &server {
                let removals = removals_of(server, prefs, false);
                self.store.removals.extend(removals);
            }
            prefs.enabled = false;
            prefs.device_id = None;
            prefs.unanswered = None;
            self.save();
        }
    }

    pub fn configure(&mut self, server_id: &str, kinds: Vec<PushKind>, include_title: bool) {
        let prefs = self.prefs_mut(server_id);
        prefs.kinds = kinds;
        prefs.include_title = include_title;
        self.save();
    }

    /// The server is being removed, or its credentials are: keep just enough to
    /// delete the device. `delete_token` also drops its own token from the vault,
    /// after the copy is made.
    pub fn forget(&mut self, target: &Target, delete_token: bool) -> Result<(), String> {
        let id = target.server.id.clone();
        self.sent.remove(&id);
        self.errors.remove(&id);
        self.answers.remove(&id);
        let removals = self
            .store
            .servers
            .get(&id)
            .map(|prefs| removals_of(&target.server, prefs, true))
            .unwrap_or_default();
        let pending = self.store.removals.iter().any(|r| r.server.id == id);
        if !removals.is_empty() || pending {
            self.keep_secret(target);
        }
        for other in self.store.removals.iter_mut().filter(|r| r.server.id == id) {
            other.forgotten = true;
        }
        self.store.removals.extend(removals);
        self.store.servers.remove(&id);
        self.targets.retain(|t| t.server.id != id);
        self.save();
        if delete_token {
            self.vault.delete(&id)?;
        }
        Ok(())
    }

    fn target(&self, server_id: &str) -> Option<&Target> {
        self.targets.iter().find(|t| t.server.id == server_id)
    }

    /// The token of a listed server, from memory or the vault.
    fn token_of(&self, target: &Target) -> Option<Token> {
        target.token.clone().or_else(|| {
            (target.server.has_token && target.server.remember_token)
                .then(|| self.vault.read(&target.server.id).ok().flatten())
                .flatten()
        })
    }

    fn usable(&self, target: &Target) -> bool {
        target.live.is_some() || !needs_secret(&target.server) || self.token_of(target).is_some()
    }

    fn client(&self, target: &Target) -> Option<Client> {
        if let Some(live) = &target.live {
            return Some(live.clone());
        }
        let token = self.token_of(target);
        if needs_secret(&target.server) && token.is_none() {
            return None;
        }
        Some(Client::for_server(&target.server, token.as_ref()))
    }

    /// A copy of a removed server's credentials, kept until its rows are deleted.
    fn keep_secret(&self, target: &Target) {
        if let Some(token) = self.token_of(target) {
            // Without the copy the delete cannot be repeated after a restart.
            let _ = self.vault.write(&vault_id(&target.server.id), &token);
        }
    }

    /// Reads what the daemon says about sending, for the settings page.
    pub fn read_status(&mut self, server_id: &str) {
        let Some(client) = self.target(server_id).and_then(|t| self.client(t)) else {
            self.answers
                .insert(server_id.to_owned(), ServerAnswer::Unreachable);
            return;
        };
        let answer = match api::status(&client) {
            Ok(status) => ServerAnswer::Status {
                available: status.available,
                reason: status.reason,
            },
            Err(e) if e.status == 404 => ServerAnswer::TooOld,
            Err(_) => ServerAnswer::Unreachable,
        };
        self.answers.insert(server_id.to_owned(), answer);
    }

    pub fn test(&mut self, server_id: &str) {
        let device = if self.native.is_mac() { "Mac" } else { "phone" };
        let device_id = self
            .store
            .servers
            .get(server_id)
            .and_then(|p| p.device_id.clone());
        let (text, failed) = match (
            device_id,
            self.target(server_id).and_then(|t| self.client(t)),
        ) {
            (None, _) => (
                format!("This {device} is not registered with the server yet."),
                true,
            ),
            (_, None) => ("The server cannot be reached right now.".to_owned(), true),
            (Some(id), Some(client)) => match api::test(&client, &id) {
                Ok(result) => test_message(&result.status, result.reason.as_deref(), device),
                Err(e) => (e.message, true),
            },
        };
        self.notice = Some((server_id.to_owned(), text, failed));
    }

    /// One pass. Returns when to try again, if something is left undone.
    pub fn sync(&mut self) -> Option<Duration> {
        let mut done = true;
        // A pass may ask for one more: a row left by the previous token goes then.
        for _ in 0..3 {
            self.again = false;
            done = self.pass();
            if !self.again {
                break;
            }
        }
        if done {
            self.attempt = 0;
            return None;
        }
        let secs = RETRY_SECS[self.attempt.min(RETRY_SECS.len() - 1)];
        Some(Duration::from_secs(secs))
    }

    /// The retry timer fired.
    pub fn retry(&mut self) -> Option<Duration> {
        self.attempt += 1;
        self.sync()
    }

    fn pass(&mut self) -> bool {
        if !self.listed {
            return true;
        }
        // No token yet (first run, or the device was offline): ask; it arrives as an event.
        if self.needs_token() && self.token.is_none() && self.configured().is_some() {
            self.request_native();
        }
        // Deletions first: a re-added server may register the same row again.
        let mut done = true;
        for removal in self.store.removals.clone() {
            done &= self.delete(&removal);
        }
        for target in self.targets.clone() {
            done &= self.register(&target);
        }
        self.drop_token();
        done
    }

    /// Somewhere is on, or a row can only be found by registering it again.
    fn needs_token(&self) -> bool {
        self.store.servers.values().any(|p| p.enabled)
            || self.store.removals.iter().any(|r| r.device_id.is_none())
    }

    /// Off everywhere: the device stops keeping a token.
    fn drop_token(&mut self) {
        if !self.store.token_requested || self.configured().is_none() || self.needs_token() {
            return;
        }
        self.native.unregister();
        self.token = None;
        self.store.token_requested = false;
        self.save();
    }

    /// A daemon in the app twice (by address and through the relay) has one row
    /// for both entries. While one of them is on, the row stays and is registered
    /// again, so that it carries that entry's choices.
    fn left_to_another(&mut self, device_id: &str) -> bool {
        let holders: Vec<String> = self
            .store
            .servers
            .iter()
            .filter(|(_, p)| p.enabled && p.device_id.as_deref() == Some(device_id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &holders {
            self.sent.remove(id);
        }
        !holders.is_empty()
    }

    /// True when there is nothing left to retry for this row.
    fn delete(&mut self, removal: &Removal) -> bool {
        let mut done = now_ms() - removal.since > REMOVAL_TTL_MS;
        // Asked first: leaving a shared row needs no call, so no reachable server.
        if !done && let Some(id) = &removal.device_id {
            done = self.left_to_another(id);
        }
        if !done {
            let listed = self
                .target(&removal.server.id)
                .filter(|_| !removal.forgotten);
            let target = match listed {
                Some(target) => target.clone(),
                None => Target {
                    server: removal.server.clone(),
                    token: removal
                        .forgotten
                        .then(|| {
                            self.vault
                                .read(&vault_id(&removal.server.id))
                                .ok()
                                .flatten()
                        })
                        .flatten(),
                    live: None,
                },
            };
            // Without its credentials nothing the server says would be about this row.
            let Some(client) = self.client(&target) else {
                return false;
            };
            let outcome = match &removal.device_id {
                Some(id) => Ok(Some(Some(id.clone()))),
                None => self.find_row(&client, removal.row.as_ref()),
            }
            .and_then(|row| match row {
                None => Ok(false),
                Some(Some(id)) if !self.left_to_another(&id) => {
                    api::remove(&client, &id).map(|()| true)
                }
                Some(_) => Ok(true),
            });
            done = match outcome {
                Ok(done) => done,
                // Gone already, or the daemon no longer lets this device in.
                Err(e) => matches!(e.status, 401 | 403 | 404),
            };
        }
        if !done {
            return false;
        }
        self.store.removals.retain(|r| !r.same(removal));
        self.save();
        let id = &removal.server.id;
        if removal.forgotten && !self.store.removals.iter().any(|r| &r.server.id == id) {
            let _ = self.vault.delete(&vault_id(id));
        }
        true
    }

    /// The id of this device's row when the registration's answer was lost: the
    /// one the daemon lists, if only one can be it, else registered again to
    /// learn it. `Some(None)` when it lists none (there is nothing to delete),
    /// `None` while there is no token to register with.
    fn find_row(
        &self,
        client: &Client,
        row: Option<&RowMatch>,
    ) -> Result<Option<Option<String>>, PushError> {
        let devices = api::status(client)?.devices;
        let mine: Vec<&api::Device> = devices
            .iter()
            .flatten()
            .filter(|d| {
                d.platform.as_deref() == Some(PLATFORM)
                    && d.app_id.as_deref() == row.map(|m| m.app_id.as_str())
                    && d.token_suffix.as_deref() == row.map(|m| m.token_suffix.as_str())
            })
            .collect();
        if let [one] = mine.as_slice() {
            return Ok(Some(Some(one.id.clone())));
        }
        if devices.is_some() && mine.is_empty() {
            return Ok(Some(None));
        }
        let (Some(info), Some(token)) = (self.configured(), self.token.as_deref()) else {
            return Ok(None);
        };
        let device = api::register(
            client,
            &Registration {
                platform: PLATFORM,
                token,
                app_id: &info.app_id,
                environment: &info.environment,
                device_name: "",
                include_title: false,
                kinds: &[],
            },
        )?;
        Ok(Some(Some(device.id)))
    }

    /// Whether another enabled entry holds this row.
    fn shared(&self, server_id: &str, device_id: &str) -> bool {
        self.store.servers.iter().any(|(id, p)| {
            id != server_id && p.enabled && p.device_id.as_deref() == Some(device_id)
        })
    }

    /// What to send for `server_id`. Entries sharing a row (`rows`) send the
    /// same, so it does not matter who was last: every kind one of them wants,
    /// and the title only when none of them has it off.
    fn choices(&self, server_id: &str, rows: &[Option<&str>]) -> Choices {
        let sharing: Vec<&ServerPrefs> = self
            .store
            .servers
            .iter()
            .filter(|(id, p)| {
                id.as_str() == server_id
                    || (p.enabled
                        && p.device_id.is_some()
                        && rows.contains(&p.device_id.as_deref()))
            })
            .map(|(_, p)| p)
            .collect();
        Choices {
            include_title: sharing.iter().all(|p| p.include_title),
            kinds: PUSH_KINDS
                .into_iter()
                .filter(|k| sharing.iter().any(|p| p.kinds.contains(k)))
                .collect(),
        }
    }

    fn register(&mut self, target: &Target) -> bool {
        let id = target.server.id.clone();
        let Some(prefs) = self.store.servers.get(&id).filter(|p| p.enabled).cloned() else {
            return true;
        };
        let (Some(info), Some(token)) = (self.configured(), self.token.clone()) else {
            return true;
        };
        let secret = self.token_of(target);
        if target.live.is_none() && needs_secret(&target.server) && secret.is_none() {
            return true;
        }
        let relay_secret = target
            .server
            .is_relay()
            .then_some(&secret)
            .and_then(|s| s.as_ref().map(|t| t.expose().to_owned()));
        let fingerprint = |c: &Choices| {
            format!(
                "{:?}",
                (
                    &target.server.base_url,
                    &relay_secret,
                    &token,
                    &c.kinds,
                    c.include_title
                )
            )
        };
        let mut choices = self.choices(&id, &[prefs.device_id.as_deref()]);
        if self.sent.get(&id) == Some(&fingerprint(&choices)) {
            return true;
        }
        let Some(client) = self.client(target) else {
            return true;
        };
        let mut posted = false;
        let result = api::status(&client).and_then(|status| {
            let row = RowMatch {
                app_id: info.app_id.clone(),
                token_suffix: suffix(&token),
            };
            if let Some(current) = self.store.servers.get_mut(&id) {
                if let Some(machine) = status.machine_id.filter(|m| !m.is_empty()) {
                    current.machine_id = Some(machine);
                }
                current.unanswered = Some(row.clone());
                self.save();
            }
            posted = true;
            // The row this POST will update may be another entry's: merge before sending.
            let mine = status.devices.iter().flatten().find(|d| {
                d.platform.as_deref() == Some(PLATFORM)
                    && d.app_id.as_deref() == Some(&row.app_id)
                    && d.token_suffix.as_deref() == Some(&row.token_suffix)
            });
            choices = self.choices(
                &id,
                &[prefs.device_id.as_deref(), mine.map(|d| d.id.as_str())],
            );
            api::register(
                &client,
                &Registration {
                    platform: PLATFORM,
                    token: &token,
                    app_id: &info.app_id,
                    environment: &info.environment,
                    device_name: &info.device_name,
                    include_title: choices.include_title,
                    kinds: &choices.kinds,
                },
            )
        });
        match result {
            Ok(device) => {
                self.sent.insert(id.clone(), fingerprint(&choices));
                self.errors.remove(&id);
                // The id is known now: nothing has to be searched for on this server.
                self.store.removals.retain(|r| {
                    r.device_id.as_deref() != Some(&device.id)
                        && (r.device_id.is_some() || r.server.id != id)
                });
                let mut stale = None;
                if let Some(current) = self.store.servers.get_mut(&id) {
                    stale = current.device_id.replace(device.id.clone());
                    current.unanswered = None;
                }
                if let Some(stale) = stale.filter(|s| s != &device.id) {
                    self.store.removals.push(Removal {
                        server: target.server.clone(),
                        device_id: Some(stale),
                        row: None,
                        forgotten: false,
                        since: now_ms(),
                    });
                }
                self.save();
                // One that turns out to be shared is corrected on the next pass;
                // unchanged entries send nothing.
                if self.shared(&id, &device.id)
                    || self.store.removals.iter().any(|r| r.server.id == id)
                {
                    self.again = true;
                }
                true
            }
            Err(e) => {
                // A refusal is an answer: no row was made. Silence or a 5xx says nothing.
                if posted
                    && (400..500).contains(&e.status)
                    && let Some(current) = self.store.servers.get_mut(&id)
                {
                    current.unanswered = None;
                    self.save();
                }
                let message = if e.status == 404 {
                    OLD_SERVER_MESSAGE.to_owned()
                } else {
                    e.message
                };
                self.errors.insert(id, message);
                // Only an unreachable or failing server is worth another try on a timer.
                e.status != 0 && e.status != 429 && e.status < 500
            }
        }
    }

    /// Where a tap leads: the paired server of that machine and the session, or
    /// `None` when either is unknown.
    pub fn resolve(&self, tap: &PushTarget) -> Option<(String, Option<Session>)> {
        let machine = tap.machine_id.as_str();
        let paired = |t: &Target| {
            t.server
                .relay_info()
                .is_some_and(|r| r.machine_id == machine)
        };
        // One added by address is found by the machine id it told at registration.
        let known = |t: &Target| {
            !t.server.is_relay()
                && self
                    .store
                    .servers
                    .get(&t.server.id)
                    .and_then(|p| p.machine_id.as_deref())
                    == Some(machine)
        };
        let matches: Vec<&Target> = self
            .targets
            .iter()
            .filter(|t| paired(t) || known(t))
            .collect();
        let target = matches
            .iter()
            .find(|t| paired(t) && self.usable(t))
            .or_else(|| matches.iter().find(|t| self.usable(t)))
            .or_else(|| matches.first())?;
        let id = target.server.id.clone();
        let session = match self
            .client(target)
            .map(|c| api::session(&c, &tap.session_id))
        {
            Some(Ok(session)) => Some(session),
            // True only when the daemon says so: an unreachable one is not an answer.
            Some(Err(e)) if e.status == 404 => return None,
            _ => None,
        };
        Some((id, session))
    }
}
