//! Changes made directly to Bot Context items: by the user through the API
//! (pinned, noted to the bot) or by the bot itself through its MCP tool.

use chrono::Utc;
use mahcode_core::SystemEvent;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;
use crate::bot_context::{
    BUDGET_CHARS, ContextItem, MAX_ITEM_CHARS, MAX_USER_ITEM_CHARS, Mutation, STATUSES, clean_text,
    is_section, looks_like_secret, render,
};
use crate::db_bot_context::WriteMeta;
use crate::db_bots::BotRecord;
use crate::error::ServerError;

/// Why an edit was refused.
#[derive(Debug)]
pub(crate) enum EditError {
    Invalid(&'static str, String),
    NotFound,
    Conflict(&'static str),
    Internal(ServerError),
}

impl From<ServerError> for EditError {
    fn from(error: ServerError) -> Self {
        Self::Internal(error)
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
pub(crate) struct ItemFields {
    pub section: Option<String>,
    pub text: Option<String>,
    pub status: Option<String>,
    pub pinned: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Editor {
    User,
    Bot,
}

/// `GET /api/bots/{id}/context`.
#[derive(Debug, Serialize)]
pub(crate) struct ContextView {
    enabled: bool,
    /// The history is still being read for the first time.
    building: bool,
    version: i64,
    updated_at: Option<i64>,
    last_attempt_at: Option<i64>,
    last_error: Option<String>,
    last_failed_at: Option<i64>,
    /// Messages read so far and in all, while the first reading runs.
    read_messages: Option<usize>,
    total_messages: Option<usize>,
    updating: bool,
    /// Where the running update is; absent before its first stage.
    progress: Option<crate::bot_context_update::Progress>,
    pending_messages: usize,
    /// Notes and shortening are off until a utility model is chosen.
    utility_missing: Option<crate::db_utility::Section>,
    rendered: String,
    rendered_chars: usize,
    budget_chars: usize,
    items: Vec<ContextItem>,
}

pub(crate) fn view(state: &AppState, bot: &BotRecord) -> Result<ContextView, ServerError> {
    let at = state.db.context_state(&bot.id)?;
    let items = state.db.context_items(&bot.id)?;
    let rendered = if bot.context_enabled {
        render(&items)
    } else {
        String::new()
    };
    let building = bot.context_enabled && !at.built;
    let history = building.then(|| crate::bot_context_update::history_read(state, bot));
    Ok(ContextView {
        enabled: bot.context_enabled,
        building,
        version: at.version,
        updated_at: at.updated_at,
        last_attempt_at: at.last_attempt_at,
        last_error: at.last_error,
        last_failed_at: at.failed_at,
        read_messages: history.map(|(read, _)| read),
        total_messages: history.map(|(_, total)| total),
        updating: crate::bot_context_update::is_updating(state, &bot.id),
        progress: crate::bot_context_update::progress_of(state, &bot.id),
        pending_messages: crate::bot_context_update::pending_messages(state, bot),
        utility_missing: crate::utility_choice::missing_for(state, bot)
            .then(|| state.db.session_section(&bot.session_id).unwrap_or_default()),
        rendered_chars: rendered.chars().count(),
        rendered,
        budget_chars: BUDGET_CHARS,
        items,
    })
}

fn checked(fields: &ItemFields, editor: Editor) -> Result<ItemFields, EditError> {
    let invalid = |code, message: &str| EditError::Invalid(code, message.to_string());
    let mut out = fields.clone();
    if out.section.as_deref().is_some_and(|s| !is_section(s)) {
        return Err(invalid("invalid_section", "unknown section"));
    }
    if out
        .status
        .as_deref()
        .is_some_and(|s| !STATUSES.contains(&s))
    {
        return Err(invalid(
            "invalid_status",
            "status must be active, archived, done or outdated",
        ));
    }
    if let Some(text) = out.text.as_deref() {
        let text = clean_text(text);
        let max = match editor {
            Editor::User => MAX_USER_ITEM_CHARS,
            Editor::Bot => MAX_ITEM_CHARS,
        };
        if text.is_empty() || text.chars().count() > max {
            return Err(invalid(
                "invalid_text",
                &format!("text must be between 1 and {max} characters"),
            ));
        }
        if editor == Editor::Bot && looks_like_secret(&text) {
            return Err(invalid("secret_rejected", "do not store credentials"));
        }
        out.text = Some(text);
    }
    Ok(out)
}

fn meta(editor: Editor) -> WriteMeta<'static> {
    let (actor, trigger) = match editor {
        Editor::User => ("user", "user"),
        Editor::Bot => ("bot", "manual"),
    };
    WriteMeta {
        actor,
        trigger,
        bookmark: None,
        // The bot's own edits happen in the chat, so it needs no note.
        note: editor == Editor::User,
        completes_build: false,
        skip_budget_archive: false,
        undoes: None,
    }
}

fn announce(state: &AppState, bot: &BotRecord, version: i64) {
    let _ = state.event_bus.publish(SystemEvent::BotContextChanged {
        session_id: bot.session_id,
        bot_id: bot.id.clone(),
        version,
    });
}

/// Add an item. User items are pinned unless they say otherwise.
pub(crate) fn add(
    state: &AppState,
    bot: &BotRecord,
    editor: Editor,
    fields: &ItemFields,
) -> Result<ContextItem, EditError> {
    let fields = checked(fields, editor)?;
    let (Some(section), Some(text)) = (fields.section, fields.text) else {
        return Err(EditError::Invalid(
            "missing_field",
            "section and text are required".into(),
        ));
    };
    let now = Utc::now().timestamp_millis();
    let item = ContextItem {
        id: Uuid::new_v4().to_string(),
        section,
        text,
        status: fields.status.unwrap_or_else(|| "active".into()),
        pinned: editor == Editor::User && fields.pinned.unwrap_or(true),
        edited_by: meta(editor).actor.into(),
        source_message_id: None,
        source_quote: None,
        created_at: now,
        updated_at: now,
        confirmed_at: None,
    };
    let written = state.db.context_write(&bot.id, meta(editor), |_| {
        Ok(vec![Mutation {
            action: "add",
            before: None,
            after: Some(item.clone()),
            quote: None,
        }])
    })?;
    announce(state, bot, written.version);
    Ok(item)
}

/// Change an item. The bot cannot change pinned ones.
pub(crate) fn patch(
    state: &AppState,
    bot: &BotRecord,
    editor: Editor,
    item_id: &str,
    fields: &ItemFields,
) -> Result<ContextItem, EditError> {
    let fields = checked(fields, editor)?;
    let mut outcome = Err(EditError::NotFound);
    let written = state.db.context_write(&bot.id, meta(editor), |items| {
        let Some(before) = items.iter().find(|i| i.id == item_id) else {
            return Ok(Vec::new());
        };
        if editor == Editor::Bot && before.pinned {
            outcome = Err(EditError::Conflict("item_pinned"));
            return Ok(Vec::new());
        }
        let mut after = before.clone();
        let content_edit = fields
            .section
            .as_ref()
            .is_some_and(|s| *s != before.section)
            || fields.text.as_ref().is_some_and(|t| *t != before.text);
        if let Some(section) = fields.section {
            after.section = section;
        }
        if let Some(text) = fields.text {
            after.text = text;
        }
        if let Some(status) = fields.status {
            after.status = status;
        }
        if editor == Editor::User {
            // A content edit pins unless the request says otherwise.
            after.pinned = fields.pinned.unwrap_or(before.pinned || content_edit);
        }
        if content_edit || editor == Editor::Bot {
            after.edited_by = meta(editor).actor.into();
        }
        after.updated_at = Utc::now().timestamp_millis();
        // Brought back, or restated by the bot: it counts as just said, so
        // neither the size cut nor age takes it straight off again. A value
        // equal to `updated_at` would be read as no confirmation.
        let restored = after.status == "active" && before.status != "active";
        if restored || (editor == Editor::Bot && content_edit) {
            after.confirmed_at = Some(after.updated_at - 1);
        }
        outcome = Ok(after.clone());
        let action = match (after.status != before.status, after.status.as_str()) {
            (true, "archived") => "archive",
            (true, "done") => "done",
            (true, "outdated") => "outdated",
            _ => "update",
        };
        Ok(vec![Mutation {
            action,
            before: Some(before.clone()),
            after: Some(after),
            quote: None,
        }])
    })?;
    if outcome.is_ok() {
        announce(state, bot, written.version);
    }
    outcome
}

pub(crate) fn delete(state: &AppState, bot: &BotRecord, item_id: &str) -> Result<(), EditError> {
    let written = state
        .db
        .context_write(&bot.id, meta(Editor::User), |items| {
            Ok(items
                .iter()
                .filter(|i| i.id == item_id)
                .map(|i| Mutation {
                    action: "delete",
                    before: Some(i.clone()),
                    after: None,
                    quote: None,
                })
                .collect())
        })?;
    if written.applied.is_empty() {
        return Err(EditError::NotFound);
    }
    announce(state, bot, written.version);
    Ok(())
}

/// Reverse one change, unless the item changed since.
pub(crate) fn undo(state: &AppState, bot: &BotRecord, change_id: &str) -> Result<(), EditError> {
    let change = state
        .db
        .context_change(&bot.id, change_id)?
        .ok_or(EditError::NotFound)?;
    if change.undone {
        return Err(EditError::Conflict("already_undone"));
    }
    let mut conflict = false;
    let meta = WriteMeta {
        completes_build: false,
        undoes: Some(change_id),
        ..meta(Editor::User)
    };
    let written = state.db.context_write(&bot.id, meta, |items| {
        let current = items.iter().find(|i| i.id == change.item_id);
        if current != change.after.as_ref() {
            conflict = true;
            // Abort the transaction, so the change stays not undone.
            return Err(ServerError::BadRequest("item changed since".into()));
        }
        Ok(vec![Mutation {
            action: "undo",
            before: change.after.clone(),
            after: change.before.clone(),
            quote: None,
        }])
    });
    match written {
        Ok(written) => {
            announce(state, bot, written.version);
            Ok(())
        }
        Err(_) if conflict => Err(EditError::Conflict("item_changed")),
        Err(error) => Err(error.into()),
    }
}
