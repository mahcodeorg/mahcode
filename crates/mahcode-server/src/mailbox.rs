//! A bot's agent mailbox: its settings, shared by the HTTP routes and the MCP
//! bot tools. `mailbox_check` watches the file.

use std::time::Instant;

use chrono::Utc;
use mahcode_core::{SessionId, SystemEvent};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::db_mailboxes::Mailbox;
use crate::git_watch;

const MAX_INSTRUCTIONS_CHARS: usize = 4_000;
/// The file a new mailbox is suggested for.
const SUGGESTED_NAME: &str = "MAILBOX.md";

/// A settings change; absent fields keep their value.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MailboxInput {
    pub enabled: Option<bool>,
    pub file: Option<String>,
    /// `branch` or `remote/branch`; empty means the remote's default branch.
    pub branch: Option<String>,
    pub instructions: Option<String>,
    /// Move the file's mailbox here from the bot that has it.
    pub take_over: Option<bool>,
}

#[derive(Debug)]
pub(crate) enum MailboxError {
    Invalid(&'static str, String),
    /// Another bot has the file.
    InUse(String),
    Internal(String),
}

impl From<crate::ServerError> for MailboxError {
    fn from(error: crate::ServerError) -> Self {
        Self::Internal(error.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LastChange {
    pub author: String,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct MailboxView {
    pub enabled: bool,
    pub file: String,
    /// `remote/branch`.
    pub branch: String,
    pub instructions: String,
    pub last_checked_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_change: Option<LastChange>,
    /// New entries wait for the bot to be free.
    pub waiting: bool,
    /// The remote is being looked at now.
    pub checking: bool,
}

pub(crate) fn view(m: &Mailbox) -> MailboxView {
    MailboxView {
        enabled: m.enabled,
        file: m.file_path.clone(),
        branch: format!("{}/{}", m.remote, m.branch),
        instructions: m.instructions.clone(),
        last_checked_at: m.last_checked_at,
        last_error: m.last_error.clone(),
        last_change: m
            .last_change_author
            .clone()
            .zip(m.last_change_at)
            .map(|(author, at)| LastChange { author, at }),
        waiting: m.waiting || m.pending_message_id.is_some(),
        checking: crate::mailbox_check::is_checking(&m.id),
    }
}

/// Tell clients to read `bot_id`'s mailbox again.
pub(crate) fn changed(state: &AppState, bot_id: &str) {
    let _ = state.event_bus.publish(SystemEvent::MailboxChanged {
        bot_id: bot_id.to_string(),
    });
}

#[derive(Debug, Serialize)]
pub(crate) struct MailboxInfo {
    pub mailbox: Option<MailboxView>,
    /// Commits with this author email count as ours.
    pub email: Option<String>,
    /// A tracked `MAILBOX.md`, when there is one.
    pub suggested_file: Option<String>,
}

fn project_dir(state: &AppState, project_id: &str) -> Result<std::path::PathBuf, MailboxError> {
    state
        .db
        .get_project_by_id(project_id)?
        .map(|p| p.path.into())
        .ok_or_else(|| MailboxError::Internal("the bot's project is gone".into()))
}

pub(crate) async fn info(state: &AppState, bot: &BotRecord) -> Result<MailboxInfo, MailboxError> {
    let dir = project_dir(state, &bot.project_id)?;
    Ok(MailboxInfo {
        mailbox: state.db.mailbox_of_bot(&bot.id)?.as_ref().map(view),
        email: git_watch::user_email(&dir).await,
        suggested_file: git_watch::find_tracked(&dir, SUGGESTED_NAME).await,
    })
}

pub(crate) fn remove(state: &AppState, bot: &BotRecord) -> Result<bool, MailboxError> {
    match state.db.mailbox_of_bot(&bot.id)? {
        Some(m) => {
            let removed = state.db.delete_mailbox(&m.id)?;
            changed(state, &bot.id);
            Ok(removed)
        }
        None => Ok(false),
    }
}

fn repo_error(message: String) -> MailboxError {
    MailboxError::Invalid("invalid_mailbox", message)
}

/// Create or change `bot`'s mailbox. Switching it on, or pointing it at
/// another file or branch, starts from the current commit.
pub(crate) async fn save(
    state: &AppState,
    bot: &BotRecord,
    input: MailboxInput,
) -> Result<(), MailboxError> {
    let own = state.db.mailbox_of_bot(&bot.id)?;
    let Some(file) = input
        .file
        .clone()
        .or_else(|| own.as_ref().map(|m| m.file_path.clone()))
    else {
        return Err(MailboxError::Invalid(
            "mailbox_file_required",
            "choose the mailbox file".into(),
        ));
    };
    let file = git_watch::clean_path(&file).map_err(repo_error)?;

    let holder = state
        .db
        .mailbox_of_file(&bot.project_id, &file)?
        .filter(|m| m.bot_id != bot.id);
    if let Some(holder) = &holder
        && input.take_over != Some(true)
    {
        let name = state
            .db
            .get_bot(&holder.bot_id)?
            .map_or_else(|| "another bot".to_string(), |b| b.name);
        return Err(MailboxError::InUse(format!(
            "`{file}` is already the mailbox of the bot \"{name}\""
        )));
    }
    let moved_from = holder.as_ref().map(|m| m.bot_id.clone());
    let moved = moved_from.is_some();
    let base = holder.or_else(|| own.clone());
    let enabled = input
        .enabled
        .unwrap_or_else(|| base.as_ref().is_none_or(|m| m.enabled));
    let instructions = match &input.instructions {
        Some(text) => text.trim().to_string(),
        None => base
            .as_ref()
            .map(|m| m.instructions.clone())
            .unwrap_or_default(),
    };
    if instructions.chars().count() > MAX_INSTRUCTIONS_CHARS {
        return Err(MailboxError::Invalid(
            "invalid_mailbox_instructions",
            format!("extra instructions are limited to {MAX_INSTRUCTIONS_CHARS} characters"),
        ));
    }

    let dir = project_dir(state, &bot.project_id)?;
    let spec = input.branch.as_deref().map(str::trim);
    let current = base.as_ref().map(|m| (m.remote.clone(), m.branch.clone()));
    // Switching off must work when the repository no longer does.
    let (root, remote, branch) = match (&current, spec, enabled) {
        (Some((remote, branch)), None, false) => (None, remote.clone(), branch.clone()),
        _ => {
            let root = git_watch::repo_root(&dir).await.map_err(repo_error)?;
            let (remote, branch) = match (&current, spec) {
                (Some(pair), None) => pair.clone(),
                _ => git_watch::resolve_branch(&root, spec)
                    .await
                    .map_err(repo_error)?,
            };
            (Some(root), remote, branch)
        }
    };

    let now = Utc::now().timestamp_millis();
    let new_file = base.as_ref().is_none_or(|m| m.file_path != file);
    let restart = new_file
        || base
            .as_ref()
            .is_none_or(|m| (enabled && !m.enabled) || m.remote != remote || m.branch != branch);

    let mut next = base.clone().unwrap_or_else(|| Mailbox {
        id: Uuid::new_v4().to_string(),
        project_id: bot.project_id.clone(),
        created_at: now,
        ..Mailbox::default()
    });
    next.bot_id = bot.id.clone();
    next.file_path = file.clone();
    next.remote = remote.clone();
    next.branch = branch.clone();
    next.instructions = instructions;
    next.enabled = enabled;
    next.generation += 1;
    next.updated_at = now;
    if moved && next.pending_message_id.take().is_some() {
        next.pending_commit = None;
        next.waiting = true;
    }
    if restart {
        next.last_commit = None;
        next.pending_commit = None;
        next.pending_message_id = None;
        next.waiting = false;
        next.last_error = None;
        next.last_checked_at = None;
        next.failures = 0;
        next.notified = false;
    }
    if new_file {
        next.last_change_author = None;
        next.last_change_at = None;
    }
    if !enabled {
        next.pending_commit = None;
        next.pending_message_id = None;
        next.waiting = false;
        next.last_error = None;
        next.failures = 0;
        next.notified = false;
    } else if let Some(root) = &root
        && restart
    {
        // Take the starting point now; offline, the first good check takes it.
        match git_watch::fetch(root, &remote, &branch, Instant::now()).await {
            Ok(tip) => {
                if !git_watch::is_file(root, &tip, &file)
                    .await
                    .map_err(repo_error)?
                {
                    return Err(MailboxError::Invalid(
                        "mailbox_file_missing",
                        format!(
                            "`{file}` is not a file on {remote}/{branch}; it must exist and be pushed"
                        ),
                    ));
                }
                next.last_commit = Some(tip);
                next.last_checked_at = Some(now);
                if git_watch::user_email(&dir).await.is_none() {
                    next.last_error = Some(crate::mailbox_check::NO_EMAIL.into());
                }
            }
            Err(error) => {
                next.last_error = Some(error);
                next.last_checked_at = Some(now);
            }
        }
    }

    if moved && let Some(own) = &own {
        state.db.delete_mailbox(&own.id)?;
    }
    state.db.put_mailbox(&next)?;
    changed(state, &bot.id);
    if let Some(previous) = &moved_from {
        changed(state, previous);
    }
    Ok(())
}

/// The `mailbox` argument of the `bot_update` tool: an object changes it,
/// `null` removes it. Automation and subagent sessions may not, as with
/// automations.
pub(crate) async fn apply_from_tool(
    state: &AppState,
    bot: &BotRecord,
    value: &serde_json::Value,
    caller: Option<SessionId>,
) -> Result<(), (&'static str, String)> {
    let session = match caller {
        Some(id) => state
            .db
            .get_session(&id)
            .map_err(|e| ("internal_error", e.to_string()))?,
        None => None,
    };
    if session.is_some_and(|s| s.automation_id.is_some() || s.parent_session_id.is_some()) {
        return Err((
            "mailbox_forbidden",
            "automation and subagent sessions cannot change a mailbox".into(),
        ));
    }
    let done = if value.is_null() {
        remove(state, bot).map(drop)
    } else {
        let input = MailboxInput::deserialize(value)
            .map_err(|e| ("invalid_mailbox", format!("mailbox: {e}")))?;
        save(state, bot, input).await
    };
    done.map_err(|error| match error {
        MailboxError::Invalid(code, message) => (code, message),
        MailboxError::InUse(message) => ("mailbox_in_use", message),
        MailboxError::Internal(message) => ("internal_error", message),
    })
}
