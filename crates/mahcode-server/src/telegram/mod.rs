//! Telegram integration, step 1: connection, account linking and settings
//! routes. Nothing received from Telegram reaches a session.
//! See `docs/plans/telegram.md`.

mod api;
mod poll;
pub(crate) mod routes;
mod store;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use api::{ApiError, TelegramApi, is_plausible_token};
use store::{BotInfo, Stored, TelegramFiles};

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
    /// Window of the wrong-code answer limit.
    pub reply_window: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll_secs: 50,
            backoff_start: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            conflict_retry: Duration::from_secs(15),
            code_ttl: Duration::from_secs(600),
            reply_window: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TelegramError {
    #[error("Telegram is not available on this daemon")]
    Unavailable,
    #[error("That does not look like a bot token. Copy the whole line @BotFather sent you.")]
    MalformedToken,
    #[error("Telegram rejected this token. Copy it again from @BotFather.")]
    BadToken,
    #[error("Telegram is not connected")]
    NotConnected,
    #[error("No Telegram account is linked")]
    NotLinked,
    #[error("A Telegram account is already linked; unlink it first")]
    AlreadyLinked,
    #[error("The Telegram bot is switched off")]
    Disabled,
    #[error("{0}")]
    Upstream(String),
    #[error("could not save the Telegram settings: {0}")]
    Storage(#[from] std::io::Error),
}

/// Why the integration is not (fully) working, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    pub code: &'static str,
    pub message: String,
    /// `true` when receiving messages is broken, not only one send.
    pub receiving: bool,
}

impl Problem {
    fn from_api(error: &ApiError, receiving: bool) -> Self {
        let (code, message) = match error {
            ApiError::Unauthorized => (
                "token_rejected",
                "Telegram rejected the bot token. It was probably revoked in @BotFather; paste the new one.".to_string(),
            ),
            ApiError::OtherPoller => (
                "conflict",
                "Another program is receiving this bot's messages with the same token. Stop it, or create a separate bot for mahcode.".to_string(),
            ),
            ApiError::Webhook => (
                "webhook",
                "This bot has a webhook set, so another service receives its messages. mahcode will not remove it: delete it in that service, or create a separate bot.".to_string(),
            ),
            ApiError::Blocked => (
                "blocked",
                "The linked account has blocked the bot. Unblock it in Telegram and try again.".to_string(),
            ),
            ApiError::RateLimited(secs) => (
                "rate_limited",
                format!("Telegram asked to slow down. Trying again in {secs} seconds."),
            ),
            ApiError::Failed(text) => ("network", format!("Problem talking to Telegram: {text}.")),
        };
        Self {
            code,
            message,
            receiving,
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
    runtime: Option<Runtime>,
    stored: Stored,
    pending: Option<PendingCode>,
    problem: Option<Problem>,
    /// The current poll task has received at least one answer.
    polling: bool,
    task: Option<JoinHandle<()>>,
    /// Bumped whenever the poll task is replaced, so a stale one cannot write.
    generation: u64,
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

#[derive(Default)]
struct Inner {
    shared: Mutex<Shared>,
    /// Serialises connect, disconnect and the on/off switch.
    ops: tokio::sync::Mutex<()>,
}

/// Cheap-to-clone handle to the integration; reaches routes as an `Extension`.
#[derive(Clone, Default)]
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

    /// Attach the storage directory and load what was saved there.
    pub fn configure(&self, dir: PathBuf) {
        self.configure_with(dir, base_url_from_env(), Timing::default());
    }

    pub(crate) fn configure_with(&self, dir: PathBuf, base_url: String, timing: Timing) {
        let files = TelegramFiles::new(dir);
        let mut shared = self.lock();
        shared.stored = files.state();
        shared.runtime = Some(Runtime {
            files,
            base_url,
            timing,
        });
    }

    /// Start polling when a bot is connected and switched on.
    pub fn start_if_enabled(&self) {
        let mut shared = self.lock();
        if shared.stored.enabled && shared.connected() {
            self.start_locked(&mut shared);
        }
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

    /// Stop polling (daemon shutdown).
    pub fn stop(&self) {
        self.lock().stop_task();
    }

    /// Validate `token` with `getMe`, store it and start polling.
    pub async fn connect(&self, token: &str) -> Result<(), TelegramError> {
        let _ops = self.inner.ops.lock().await;
        let token = token.trim();
        if !is_plausible_token(token) {
            return Err(TelegramError::MalformedToken);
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
        }
        shared.stored.bot = Some(BotInfo {
            id: me.id,
            name: me.display_name(),
            username,
        });
        shared.stored.enabled = true;
        shared.pending = None;
        shared.save()?;
        if shared.stored.links.is_empty() {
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
        shared.runtime()?.files.remove_token()?;
        shared.stored.enabled = false;
        shared.stored.bot = None;
        shared.stored.links.clear();
        shared.save()
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<(), TelegramError> {
        let _ops = self.inner.ops.lock().await;
        let mut shared = self.lock();
        if !shared.connected() {
            return Err(TelegramError::NotConnected);
        }
        shared.stored.enabled = enabled;
        shared.save()?;
        if enabled {
            self.start_locked(&mut shared);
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
        if shared.stored.links.remove(&user_id).is_none() {
            return Err(TelegramError::NotLinked);
        }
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

    /// Settings view. `can_manage` is false for relay callers, who never see
    /// the linking code.
    pub fn status_json(&self, can_manage: bool) -> Value {
        let shared = self.lock();
        let connected = shared.connected();
        let enabled = connected && shared.stored.enabled;
        let linked = !shared.stored.links.is_empty();
        let state = if !connected {
            "not_connected"
        } else if enabled && shared.problem.as_ref().is_some_and(|p| p.receiving) {
            "error"
        } else if enabled && !shared.polling {
            "connecting"
        } else if linked {
            "linked"
        } else {
            "connected"
        };
        let bot = shared
            .stored
            .bot
            .as_ref()
            .filter(|_| connected)
            .map(|b| json!({ "name": b.name, "username": b.username }));
        let accounts: Vec<Value> = shared
            .stored
            .links
            .iter()
            .filter(|_| connected)
            .map(|(id, link)| {
                json!({
                    "user_id": id.to_string(),
                    "name": link.name,
                    "username": link.username,
                    "linked_at": link.linked_at,
                })
            })
            .collect();
        let link = shared
            .pending
            .as_ref()
            .filter(|p| can_manage && connected && !linked && p.expires > Instant::now())
            .zip(shared.stored.bot.as_ref())
            .map(|(pending, bot)| {
                let url = format!("https://t.me/{}?start={}", bot.username, pending.code);
                json!({ "qr": qr_rows(&url), "url": url, "expires_at": pending.expires_at })
            });
        json!({
            "state": state,
            "enabled": enabled,
            "can_manage": can_manage,
            "bot": bot,
            "accounts": accounts,
            "link": link,
            "error": shared.problem.as_ref().filter(|_| connected)
                .map(|p| json!({ "code": p.code, "message": p.message })),
        })
    }
}

/// QR modules as rows of `0`/`1`, drawn by the client.
fn qr_rows(text: &str) -> Vec<String> {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M) else {
        return Vec::new();
    };
    code.to_colors()
        .chunks(code.width())
        .map(|row| {
            row.iter()
                .map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' })
                .collect()
        })
        .collect()
}
