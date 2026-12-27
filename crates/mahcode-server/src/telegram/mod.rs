//! Telegram integration: connection, account linking and settings routes, and
//! the chats with Project Bots and (on a second bot) personal bots. See
//! `docs/plans/telegram.md`.

pub(crate) mod answers;
mod access;
mod api;
pub(crate) mod bot_settings;
mod chat_store;
pub(crate) mod deliver;
mod files_in;
mod files_out;
mod format;
mod inbound;
mod notice;
mod outbound;
mod pairing;
mod personal_chat;
mod poll;
mod privacy_notice;
mod problem;
mod prompts;
mod reply_images;
mod requests;
mod roles;
pub(crate) mod routes;
mod routes_personal;
mod status;
mod stop;
mod store;
pub(crate) mod tool;
mod voice_in;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_chat;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use mahcode_core::{MessageId, SessionId};
use tokio::task::{AbortHandle, JoinHandle};

use crate::db::Database;
use crate::routes::AppState;
use crate::voice::Voice;

use api::{ApiError, Button, Chat, TelegramApi, is_plausible_token};
pub(crate) use problem::TelegramError;
use problem::Problem;
pub(crate) use roles::Role;
use chat_store::ChatData;
use store::{BotInfo, Stored, TelegramFiles};
pub(crate) use prompts::new_id;

/// Loopback-only override of the Bot API base URL, for local end-to-end runs
/// against a fake server.
const BASE_URL_ENV: &str = "MAHCODE_TELEGRAM_API_URL";

const TEST_MESSAGE: &str = "Test message from mahcode. Telegram is connected.";

/// Delays and limits; shortened by tests.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    pub poll_secs: u64,
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    pub conflict_retry: Duration,
    pub code_ttl: Duration,
    /// Life of an invitation to a personal bot.
    pub invite_ttl: Duration,
    /// Window of the wrong-code answer limit.
    pub reply_window: Duration,
    /// Life of the "Who is this for?" buttons.
    pub choice_ttl: Duration,
    /// How often unanswered messages are looked at.
    pub tick: Duration,
    /// How long an album waits for its next message.
    pub album_wait: Duration,
    /// Longest a stop waits for a request on its way to Telegram. Well below
    /// what a service manager allows before it kills the daemon.
    pub stop_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll_secs: 50,
            backoff_start: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            conflict_retry: Duration::from_secs(15),
            code_ttl: Duration::from_secs(600),
            invite_ttl: Duration::from_secs(7 * 24 * 3600),
            reply_window: Duration::from_secs(60),
            choice_ttl: Duration::from_secs(600),
            tick: Duration::from_secs(1),
            album_wait: Duration::from_millis(1500),
            stop_wait: Duration::from_secs(5),
        }
    }
}

struct PendingCode {
    code: String,
    expires: Instant,
    expires_at: i64,
}

struct Runtime {
    files: TelegramFiles,
    base_url: String,
    timing: Timing,
}

#[derive(Default)]
struct Shared {
    role: Role,
    runtime: Option<Runtime>,
    stored: Stored,
    pending: Option<PendingCode>,
    problem: Option<Problem>,
    /// The current poll task has received at least one answer.
    polling: bool,
    task: Option<JoinHandle<()>>,
    /// Bumped whenever the poll task is replaced, so a stale one cannot write.
    generation: u64,
    chat: ChatData,
    /// Stored messages being delivered right now.
    in_flight: HashSet<MessageId>,
    /// Per session, closed when the latest delivery has taken its place.
    order: HashMap<SessionId, tokio::sync::oneshot::Receiver<()>>,
    /// The transcriber of voice messages, shared by both bots.
    voice: Option<Arc<dyn Voice>>,
    /// Requests being answered right now.
    responding: HashSet<String>,
    /// Albums already answered with why they were not taken.
    refused_albums: VecDeque<String>,
    /// When a request's message may be tried again.
    retry_at: HashMap<String, Instant>,
    limit: tool::SendLimit,
    /// Sessions whose answer waits for the approval of its images.
    approving: Vec<uuid::Uuid>,
    /// The daemon the chat talks to, and its answer watcher.
    app: Option<AppState>,
    watcher: Option<JoinHandle<()>>,
    /// Set by a stop: no request is sent after it.
    stopping: bool,
    /// The task sending a request now, or the last one that did.
    sending_task: Option<AbortHandle>,
}

impl Shared {
    fn runtime(&self) -> Result<&Runtime, TelegramError> {
        self.runtime.as_ref().ok_or(TelegramError::Unavailable)
    }

    fn save(&self) -> Result<(), TelegramError> {
        Ok(self.runtime()?.files.save_state(&self.stored)?)
    }

    fn api(&self) -> Result<TelegramApi, TelegramError> {
        let runtime = self.runtime()?;
        let token = runtime.files.token().ok_or(TelegramError::NotConnected)?;
        TelegramApi::new(&runtime.base_url, token)
            .map_err(|error| TelegramError::Upstream(error.to_string()))
    }

    fn save_chat(&self) -> Result<(), TelegramError> {
        Ok(self.runtime()?.files.save_chat(&self.chat)?)
    }

    fn save_chat_logged(&self) {
        if let Err(error) = self.save_chat() {
            tracing::warn!(%error, "telegram: could not save the chat state");
        }
    }

    /// Connected and switched on.
    fn active(&self) -> bool {
        self.stored.enabled && self.connected()
    }

    /// The only senders ever listened to: a linked account in its private chat.
    fn owner_of(&self, user_id: i64, chat: &Chat) -> bool {
        chat.kind == "private"
            && self
                .stored
                .links
                .get(&user_id)
                .is_some_and(|link| link.chat_id == chat.id)
    }

    fn connected(&self) -> bool {
        self.stored.bot.is_some()
            && self
                .runtime
                .as_ref()
                .is_some_and(|rt| rt.files.token().is_some())
    }

    fn stop_task(&mut self) {
        self.generation += 1;
        self.polling = false;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

struct Inner {
    shared: Mutex<Shared>,
    /// Serialises connect, disconnect and the on/off switch of both bots.
    ops: Arc<tokio::sync::Mutex<()>>,
    /// Keeps the parts of outgoing messages together.
    send_order: Arc<tokio::sync::Mutex<()>>,
    /// Held while a request is sent and saved as sent; a stop waits for it.
    sending: Arc<tokio::sync::Mutex<()>>,
    /// Set on the system bot's handle.
    personal: std::sync::OnceLock<TelegramHandle>,
    /// Set on the personal bot's handle.
    system: std::sync::OnceLock<Weak<Inner>>,
}

/// Which handle serves which daemon (by its database).
type Handles = Vec<(Weak<Database>, TelegramHandle)>;
static HANDLES: LazyLock<Mutex<Handles>> = LazyLock::new(Mutex::default);

/// Cheap-to-clone handle to one Telegram bot. The default one is the system
/// bot's, which reaches routes as an `Extension` and leads to the personal one.
#[derive(Clone)]
pub(crate) struct TelegramHandle {
    inner: Arc<Inner>,
}

fn base_url_from_env() -> String {
    let allowed = std::env::var(BASE_URL_ENV).ok().filter(|value| {
        url::Url::parse(value)
            .ok()
            .and_then(|url| url.host_str().map(crate::ws::is_loopback_host))
            .unwrap_or(false)
    });
    allowed.unwrap_or_else(|| api::DEFAULT_BASE_URL.to_string())
}

impl TelegramHandle {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.inner
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Serve `state`'s bots: deliver to their sessions and watch for answers.
    pub fn attach(&self, state: AppState) {
        {
            let mut handles = HANDLES.lock().unwrap_or_else(PoisonError::into_inner);
            handles.retain(|(db, _)| db.strong_count() > 0);
            handles.push((Arc::downgrade(&state.db), self.clone()));
        }
        self.watch(state.clone());
        self.personal().watch(state);
    }

    fn watch(&self, state: AppState) {
        let watcher = tokio::spawn(answers::watch(self.clone(), state.clone()));
        let mut shared = self.lock();
        shared.app = Some(state);
        shared.stopping = false;
        if let Some(old) = shared.watcher.replace(watcher) {
            old.abort();
        }
    }

    pub(crate) fn for_state(state: &AppState) -> Option<Self> {
        let handles = HANDLES.lock().unwrap_or_else(PoisonError::into_inner);
        handles
            .iter()
            .rev()
            .find(|(db, _)| std::ptr::eq(db.as_ptr(), Arc::as_ptr(&state.db)))
            .map(|(_, handle)| handle.clone())
    }

    /// The charter's view of a bot: `Some(report_important_events)` when its
    /// Telegram bot is connected and it has someone to talk to there.
    pub(crate) fn charter(state: &AppState, bot_id: &str) -> Option<bool> {
        let bot = state.db.get_bot(bot_id).ok().flatten()?;
        let handle = Self::for_bot(state, &bot)?;
        {
            let shared = handle.lock();
            if !shared.active() || !shared.serves(&state.db, &bot) {
                return None;
            }
            if shared.recipients(&bot).is_empty() {
                return None;
            }
        }
        let settings = state.db.bot_telegram(bot_id).ok()?;
        Some(settings.important)
    }

    fn app(&self) -> Option<AppState> {
        self.lock().app.clone()
    }

    fn timing(&self) -> Timing {
        self.lock()
            .runtime
            .as_ref()
            .map(|rt| rt.timing)
            .unwrap_or_default()
    }

    /// The API client while the integration is on.
    fn api(&self) -> Option<TelegramApi> {
        let shared = self.lock();
        shared.active().then(|| shared.api().ok()).flatten()
    }

    fn note_problem(&self, problem: Problem) {
        let mut shared = self.lock();
        if !shared.problem.as_ref().is_some_and(|p| p.receiving) {
            shared.problem = Some(problem);
        }
    }

    /// A message from the daemon itself, not from a bot.
    async fn say(&self, chat_id: i64, text: &str, buttons: &[Button]) {
        let Some(api) = self.api() else { return };
        let mut result = if buttons.is_empty() {
            api.send_message(chat_id, text).await
        } else {
            api.send_buttons(chat_id, text, buttons).await
        };
        if let Err(ApiError::RateLimited(secs)) = result {
            tokio::time::sleep(Duration::from_secs(secs.min(60))).await;
            result = if buttons.is_empty() {
                api.send_message(chat_id, text).await
            } else {
                api.send_buttons(chat_id, text, buttons).await
            };
        }
        if let Err(error) = result {
            tracing::warn!(%error, "telegram: could not send a reply");
            self.note_problem(Problem::from_api(&error, false));
        }
    }

    /// Something a bot (or the daemon on its behalf) tells one chat. Silent
    /// when the bot is gone or switched off.
    async fn notice(&self, bot_id: &str, chat_id: i64, text: &str) {
        let Some(state) = self.app() else { return };
        let Ok(Some(bot)) = state.db.get_bot(bot_id) else {
            return;
        };
        if let Err(error) = self.send_as_bot(&bot, Some(chat_id), text).await {
            tracing::debug!(%error, "telegram: message not sent");
        }
    }

    /// Attach the storage directory and load what was saved there.
    pub fn configure(&self, dir: PathBuf) {
        self.configure_with(dir, base_url_from_env(), Timing::default());
    }

    pub(crate) fn configure_with(&self, dir: PathBuf, base_url: String, timing: Timing) {
        let beside = dir.with_file_name(roles::PERSONAL_DIR);
        self.personal()
            .load(beside, base_url.clone(), timing);
        self.load(dir, base_url, timing);
    }

    /// Give both bots their transcriber.
    pub(crate) fn set_voice(&self, voice: Arc<dyn Voice>) {
        self.lock().voice = Some(voice.clone());
        self.personal().lock().voice = Some(voice);
    }

    fn load(&self, dir: PathBuf, base_url: String, timing: Timing) {
        let files = TelegramFiles::new(dir);
        let mut shared = self.lock();
        shared.stored = files.state();
        shared.chat = files.chat();
        shared.runtime = Some(Runtime {
            files,
            base_url,
            timing,
        });
    }

    /// Start polling when a bot is connected and switched on.
    pub fn start_if_enabled(&self) {
        self.personal().start();
        self.start();
    }

    fn start(&self) {
        {
            let mut shared = self.lock();
            if !shared.active() {
                return;
            }
            self.start_locked(&mut shared);
        }
        // Stored but never delivered, for example after a crash.
        self.redeliver();
    }

    fn start_locked(&self, shared: &mut Shared) {
        shared.stop_task();
        shared.problem = None;
        let (Ok(api), Ok(runtime)) = (shared.api(), shared.runtime()) else {
            return;
        };
        let timing = runtime.timing;
        shared.task = Some(tokio::spawn(poll::run(
            self.clone(),
            api,
            timing,
            shared.generation,
        )));
    }

    /// Stop polling and watching (daemon shutdown). A request already on its
    /// way is waited for, so that it is saved as sent and not sent again after
    /// a restart. One that takes too long is given up and will be sent again:
    /// better twice than never.
    pub async fn stop(&self) {
        let personal = self.personal();
        personal.halt();
        self.halt();
        let sent = async {
            drop(personal.inner.sending.lock().await);
            drop(self.inner.sending.lock().await);
        };
        if tokio::time::timeout(self.timing().stop_wait, sent)
            .await
            .is_err()
        {
            tracing::warn!("telegram: stopped before a request was confirmed as sent");
            for handle in [&personal, self] {
                if let Some(task) = handle.lock().sending_task.take() {
                    task.abort();
                }
            }
        }
    }

    fn halt(&self) {
        let mut shared = self.lock();
        shared.stopping = true;
        shared.stop_task();
        if let Some(watcher) = shared.watcher.take() {
            watcher.abort();
        }
    }

    /// Validate `token` with `getMe`, store it and start polling.
    pub async fn connect(&self, token: &str) -> Result<(), TelegramError> {
        let _ops = self.inner.ops.lock().await;
        let token = token.trim();
        if !is_plausible_token(token) {
            return Err(TelegramError::MalformedToken);
        }
        let same = TelegramError::SameToken(match self.role() {
            Role::System => {
                "That is the personal bots' Telegram bot. Create another bot in @BotFather for the system bot."
            }
            Role::Personal => {
                "That is the system bot's Telegram bot. Create a second bot in @BotFather for personal bots."
            }
        });
        // Two pollers of one bot would take each other's messages.
        let taken = |id: Option<i64>| {
            self.other().is_some_and(|other| {
                let shared = other.lock();
                let stored = shared.runtime.as_ref().and_then(|r| r.files.token());
                stored.is_some_and(|stored| {
                    stored == token || (id.is_some() && shared.stored.bot.as_ref().map(|b| b.id) == id)
                })
            })
        };
        if taken(None) {
            return Err(same);
        }
        let base_url = self.lock().runtime()?.base_url.clone();
        let api = TelegramApi::new(&base_url, token.to_string())
            .map_err(|error| TelegramError::Upstream(error.to_string()))?;
        let me = api.get_me().await.map_err(|error| match error {
            ApiError::Unauthorized => TelegramError::BadToken,
            other => TelegramError::Upstream(Problem::from_api(&other, false).message),
        })?;
        let Some(username) = me.username.clone().filter(|_| me.is_bot) else {
            return Err(TelegramError::BadToken);
        };
        if taken(Some(me.id)) {
            return Err(same);
        }
        let mut shared = self.lock();
        shared.stop_task();
        shared.runtime()?.files.save_token(token)?;
        // Links and the offset belong to one bot; a new token for it keeps them.
        if shared.stored.offset_bot_id != Some(me.id) {
            shared.stored.offset = 0;
            shared.stored.offset_bot_id = Some(me.id);
        }
        if shared.stored.bot.as_ref().is_none_or(|bot| bot.id != me.id) {
            shared.stored.links.clear();
            shared.stored.invites.clear();
            // Message ids belong to one Telegram bot.
            shared.chat = ChatData::default();
            shared.save_chat()?;
        }
        shared.stored.bot = Some(BotInfo {
            id: me.id,
            name: me.display_name(),
            username,
        });
        shared.stored.enabled = true;
        shared.pending = None;
        shared.save()?;
        if shared.role == Role::System && shared.stored.links.is_empty() {
            Self::new_code_locked(&mut shared)?;
        }
        self.start_locked(&mut shared);
        Ok(())
    }

    /// Forget the token, the bot and every linked account.
    pub async fn disconnect(&self) -> Result<(), TelegramError> {
        let _ops = self.inner.ops.lock().await;
        let mut shared = self.lock();
        shared.stop_task();
        shared.pending = None;
        shared.problem = None;
        requests::retire(&mut shared, None);
        shared.runtime()?.files.remove_token()?;
        shared.stored.enabled = false;
        shared.stored.bot = None;
        shared.stored.links.clear();
        shared.stored.invites.clear();
        shared.chat = ChatData::default();
        shared.save_chat()?;
        shared.save()
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<(), TelegramError> {
        let _ops = self.inner.ops.lock().await;
        let mut shared = self.lock();
        if !shared.connected() {
            return Err(TelegramError::NotConnected);
        }
        if !enabled {
            requests::retire(&mut shared, None);
            shared.save_chat()?;
        }
        shared.stored.enabled = enabled;
        shared.save()?;
        if enabled {
            self.start_locked(&mut shared);
            drop(shared);
            self.redeliver();
        } else {
            shared.stop_task();
            shared.problem = None;
        }
        Ok(())
    }

    fn new_code_locked(shared: &mut Shared) -> Result<(), TelegramError> {
        let ttl = shared.runtime()?.timing.code_ttl;
        let mut bytes = [0_u8; 16];
        getrandom::getrandom(&mut bytes).map_err(std::io::Error::other)?;
        shared.pending = Some(PendingCode {
            code: crate::relay_proto::ids::b64url(&bytes),
            expires: Instant::now() + ttl,
            expires_at: chrono::Utc::now().timestamp() + ttl.as_secs() as i64,
        });
        Ok(())
    }

    /// Replace the one-time linking code.
    pub fn renew_code(&self) -> Result<(), TelegramError> {
        let mut shared = self.lock();
        if !shared.connected() {
            return Err(TelegramError::NotConnected);
        }
        if !shared.stored.links.is_empty() {
            return Err(TelegramError::AlreadyLinked);
        }
        Self::new_code_locked(&mut shared)
    }

    pub fn unlink(&self, user_id: i64) -> Result<(), TelegramError> {
        let mut shared = self.lock();
        let Some(link) = shared.stored.links.remove(&user_id) else {
            return Err(TelegramError::NotLinked);
        };
        requests::retire(&mut shared, Some(link.chat_id));
        shared.chat.forget_chat(link.chat_id);
        shared.save_chat()?;
        if shared.problem.as_ref().is_some_and(|p| !p.receiving) {
            shared.problem = None;
        }
        shared.save()
    }

    pub async fn send_test(&self) -> Result<(), TelegramError> {
        let (api, chats) = {
            let shared = self.lock();
            if !shared.connected() {
                return Err(TelegramError::NotConnected);
            }
            if !shared.stored.enabled {
                return Err(TelegramError::Disabled);
            }
            let chats: Vec<i64> = shared.stored.links.values().map(|l| l.chat_id).collect();
            (shared.api()?, chats)
        };
        if chats.is_empty() {
            return Err(TelegramError::NotLinked);
        }
        for chat_id in chats {
            if let Err(error) = api.send_message(chat_id, TEST_MESSAGE).await {
                let problem = Problem::from_api(&error, false);
                let message = problem.message.clone();
                let mut shared = self.lock();
                if !shared.problem.as_ref().is_some_and(|p| p.receiving) {
                    shared.problem = Some(problem);
                }
                return Err(TelegramError::Upstream(message));
            }
        }
        let mut shared = self.lock();
        if shared.problem.as_ref().is_some_and(|p| !p.receiving) {
            shared.problem = None;
        }
        Ok(())
    }
}
