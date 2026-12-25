//! What the lock refused: kept for the bot's overview, and told to the owner
//! on the system Telegram bot, grouped so it cannot be used to flood them.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use rusqlite::params;
use serde::Serialize;

use crate::AppState;
use crate::db::Database;
use crate::error::ServerError;

use super::paths::Protected;

/// One notice per bot in this time; later attempts are counted into the next.
const WINDOW: Duration = Duration::from_secs(10 * 60);
const KEPT: i64 = 200;
const SHOWN: usize = 20;
const DETAIL_CHARS: usize = 160;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Block {
    pub at: String,
    pub tool: String,
    pub detail: String,
}

impl Database {
    pub(crate) fn add_lock_block(&self, bot_id: &str, block: &Block) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO lock_blocks (bot_id, at, tool, detail) VALUES (?1, ?2, ?3, ?4)",
            params![bot_id, block.at, block.tool, block.detail],
        )?;
        conn.execute(
            "DELETE FROM lock_blocks WHERE bot_id = ?1 AND id NOT IN
               (SELECT id FROM lock_blocks WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2)",
            params![bot_id, KEPT],
        )?;
        Ok(())
    }

    pub(crate) fn delete_lock_blocks(&self, bot_id: &str) -> Result<(), ServerError> {
        self.lock().execute("DELETE FROM lock_blocks WHERE bot_id = ?1", params![bot_id])?;
        Ok(())
    }

    /// Newest first.
    pub(crate) fn lock_blocks(&self, bot_id: &str, limit: usize) -> Result<Vec<Block>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT at, tool, detail FROM lock_blocks WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![bot_id, limit as i64], |row| {
            Ok(Block { at: row.get(0)?, tool: row.get(1)?, detail: row.get(2)? })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
}

/// A detail fit for a list and a message: one short line, no address secrets
/// and nothing that looks like a key.
pub(crate) fn scrub(raw: &str) -> String {
    let mut text = raw.to_string();
    if let Ok(mut url) = url::Url::parse(raw)
        && url.has_host()
    {
        url.set_query(None);
        url.set_fragment(None);
        let _ = url.set_username("");
        let _ = url.set_password(None);
        text = url.to_string();
    }
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.len() >= 24 && word.chars().any(|c| c.is_ascii_digit()) {
            out.push('…');
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(if c.is_control() { ' ' } else { c });
        }
    }
    flush(&mut word, &mut out);
    if out.chars().count() > DETAIL_CHARS {
        out = out.chars().take(DETAIL_CHARS).chain(['…']).collect();
    }
    out
}

/// Which attempts are told at once and which are counted.
#[derive(Default)]
pub(crate) struct Grouping(HashMap<String, (Instant, usize)>);

impl Grouping {
    /// `true`: tell this one now and open a window for `key`.
    pub(crate) fn first(&mut self, key: &str, now: Instant) -> bool {
        match self.0.get_mut(key) {
            Some((since, held)) if now.duration_since(*since) < WINDOW => {
                *held += 1;
                false
            }
            _ => {
                self.0.insert(key.to_string(), (now, 0));
                true
            }
        }
    }

    /// The attempts held back in the window that ended; a further window
    /// starts when there were any.
    pub(crate) fn close(&mut self, key: &str, now: Instant) -> usize {
        match self.0.remove(key) {
            Some((_, held)) if held > 0 => {
                self.0.insert(key.to_string(), (now, 0));
                held
            }
            _ => 0,
        }
    }
}

static GROUPS: LazyLock<Mutex<Grouping>> = LazyLock::new(Default::default);

fn groups() -> std::sync::MutexGuard<'static, Grouping> {
    GROUPS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where a bot's refusals go.
#[derive(Clone)]
pub(crate) struct BlockLog {
    state: AppState,
    bot_id: String,
}

impl BlockLog {
    pub(crate) fn new(state: &AppState, bot_id: &str) -> Self {
        Self { state: state.clone(), bot_id: bot_id.to_string() }
    }

    pub(crate) fn state(&self) -> &AppState {
        &self.state
    }

    pub(crate) fn bot_id(&self) -> &str {
        &self.bot_id
    }

    pub(crate) fn protected(&self) -> Protected {
        let attachments = self.state.transcript_mgr.all_attachments_dir();
        Protected::current(attachments.parent().map(Into::into))
    }

    /// The daemon's own folder for copies handed to other programs.
    #[cfg(all(unix, feature = "browser"))]
    pub(crate) fn staging(&self) -> std::path::PathBuf {
        let attachments = self.state.transcript_mgr.all_attachments_dir();
        attachments.parent().unwrap_or(&attachments).join("locked-uploads")
    }

    /// Record one refusal. Nothing here can fail the caller's turn.
    pub(crate) fn record(&self, tool: &str, detail: &str) {
        let block = Block { at: Utc::now().to_rfc3339(), tool: tool.into(), detail: scrub(detail) };
        tracing::info!(bot_id = %self.bot_id, tool, "refused by the folder lock");
        if let Err(error) = self.state.db.add_lock_block(&self.bot_id, &block) {
            tracing::warn!(%error, "could not record a refused attempt");
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let key = format!("{:p}/{}", std::sync::Arc::as_ptr(&self.state.db), self.bot_id);
        if !groups().first(&key, Instant::now()) {
            return;
        }
        let name = self.state.db.get_bot(&self.bot_id).ok().flatten().map(|b| b.name);
        let name = name.unwrap_or_else(|| "A personal bot".into());
        let state = self.state.clone();
        let bot_id = self.bot_id.clone();
        runtime.spawn(async move {
            // The path or address comes from the chat.
            let text = if state.db.is_private_bot(&bot_id).unwrap_or(true) {
                format!("🔒 {name} is locked to its folder and was refused 1 attempt: {}", block.tool)
            } else {
                format!(
                    "🔒 {name} is locked to its folder and was refused: {} — {}",
                    block.tool, block.detail
                )
            };
            tell(&state, &text).await;
            loop {
                tokio::time::sleep(WINDOW).await;
                let held = groups().close(&key, Instant::now());
                if held == 0 {
                    break;
                }
                let text = format!(
                    "🔒 {name}: {held} more refused attempt(s) in the last 10 minutes. See its overview in mahcode."
                );
                tell(&state, &text).await;
            }
        });
    }
}

async fn tell(state: &AppState, text: &str) {
    if let Some(telegram) = crate::telegram::TelegramHandle::for_state(state) {
        telegram.notify_owner(text).await;
    }
}

/// `GET /api/bots/{id}/blocked`
pub(crate) async fn list(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.lock_blocks(&id, SHOWN) {
        Ok(blocks) => Json(blocks).into_response(),
        Err(error) => crate::routes_bots::err_resp(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            error.to_string(),
        ),
    }
}
