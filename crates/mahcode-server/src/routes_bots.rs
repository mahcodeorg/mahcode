//! HTTP routes for Project Bots CRUD (`/api/bots` and
//! `/api/projects/{project_id}/bots`).

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::Utc;
use mahcode_core::{SessionStatus, SystemEvent};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::db_utility::Section;
use crate::AppState;
use crate::db_bots::{
    BotCheckpointRecord, BotPatch, BotRecord, DEFAULT_AUTO_COMPACT_TOKENS,
    DEFAULT_KEEP_RECENT_TURNS,
};
use crate::db::ProjectRecord;
use crate::error::ServerError;
use crate::personal::{BotKind, BotPermissions};
use crate::session_attention::{SessionAttention, session_attention_for};
use crate::session_delete::delete_idle_session_tree;
use crate::session_launch::{NewSession, create_session_in_project};

const DEFAULT_BOT_ICON: &str = "bot";
const DEFAULT_BOT_COLOR: &str = "purple";
const MAX_BOT_NAME_CHARS: usize = 48;
const MAX_BOT_DESCRIPTION_CHARS: usize = 160;
const MAX_BOT_BADGE_CHARS: usize = 32;
const MAX_BOT_INSTRUCTIONS_CHARS: usize = 20_000;
const MIN_KEEP_RECENT_TURNS: i64 = 1;
const MAX_KEEP_RECENT_TURNS: i64 = 20;

#[derive(Debug, Default, Deserialize)]
pub struct ListBotsQuery {
    pub project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateBotRequest {
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub instructions: Option<String>,
    pub model: Option<String>,
    pub compactor_model: Option<String>,
    pub compactor_prompt: Option<String>,
    pub auto_compact_tokens: Option<i64>,
    pub auto_compact_on_idle: Option<bool>,
    pub keep_recent_turns: Option<i64>,
    pub context_enabled: Option<bool>,
    pub quota_resume_enabled: Option<bool>,
    /// General or Private utility model; absent takes the default for new bots.
    pub utility: Option<Section>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateBotRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub instructions: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub compactor_model: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub compactor_prompt: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub auto_compact_tokens: Option<Option<i64>>,
    pub auto_compact_on_idle: Option<bool>,
    pub keep_recent_turns: Option<i64>,
    pub context_enabled: Option<bool>,
    pub telegram_enabled: Option<bool>,
    pub telegram_important: Option<bool>,
    /// Empty restores the avatar's default.
    pub telegram_emoji: Option<String>,
    pub quota_resume_enabled: Option<bool>,
    /// The switches of a personal bot.
    pub permissions: Option<BotPermissions>,
    /// Who a personal bot belongs to; empty clears it.
    pub belongs_to: Option<String>,
    pub utility: Option<Section>,
}

/// Enriched bot representation returned by REST endpoints.
#[derive(Debug, Clone, Serialize)]
pub struct BotView {
    #[serde(flatten)]
    pub bot: BotRecord,
    pub status: SessionStatus,
    pub compacting: bool,
    /// The chat is being summarized for a model switch.
    pub summarizing: bool,
    pub unread: bool,
    /// True when the latest compaction checkpoint is newer than `last_read_at` (or never read).
    #[serde(default)]
    pub compacted_since_read: bool,
    pub attention: Option<SessionAttention>,
    pub context_tokens: Option<u64>,
    pub selected_model: Option<String>,
    /// Which utility model does this bot's background work.
    pub utility: Section,
    pub managed_session_count: usize,
    pub schedule_count: usize,
    pub latest_checkpoint: Option<BotCheckpointRecord>,
    pub telegram_enabled: bool,
    pub telegram_important: bool,
    /// Custom emoji, empty for the default.
    pub telegram_emoji: String,
    pub telegram_default_emoji: &'static str,
    /// A personal bot's folder.
    pub folder: Option<String>,
    /// Who a personal bot belongs to; empty when not said.
    pub belongs_to: String,
    /// Folder requests of a personal bot that wait for the owner.
    #[serde(skip_serializing_if = "is_zero")]
    pub access_waiting: usize,
    /// A personal bot's private chat setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private: Option<bool>,
    /// The person has not been told yet that the chat is private.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub private_notice_pending: bool,
    /// Active quota-limit block on the bot's session or most recent faulted managed session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_blocked: Option<crate::quota_block::QuotaBlockInfo>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub(crate) fn err_resp(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "error": code, "message": message.into() })),
    )
        .into_response()
}

pub(crate) fn validate_name(raw: &str) -> Result<String, (&'static str, String)> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > MAX_BOT_NAME_CHARS {
        return Err((
            "invalid_name",
            format!("bot name must be between 1 and {MAX_BOT_NAME_CHARS} characters"),
        ));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn validate_badge_field(
    raw: &str,
    field: &str,
    code: &'static str,
) -> Result<String, (&'static str, String)> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > MAX_BOT_BADGE_CHARS {
        return Err((
            code,
            format!("bot {field} must be between 1 and {MAX_BOT_BADGE_CHARS} characters"),
        ));
    }
    Ok(trimmed.to_string())
}

/// Collapse all whitespace (newlines included) to single spaces and enforce the
/// length cap. An empty result is valid and clears the description.
pub(crate) fn validate_description(raw: &str) -> Result<String, (&'static str, String)> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > MAX_BOT_DESCRIPTION_CHARS {
        return Err((
            "invalid_description",
            format!("bot description must be at most {MAX_BOT_DESCRIPTION_CHARS} characters"),
        ));
    }
    Ok(collapsed)
}

pub(crate) fn validate_instructions(raw: &str) -> Result<String, (&'static str, String)> {
    if raw.chars().count() > MAX_BOT_INSTRUCTIONS_CHARS {
        return Err((
            "invalid_instructions",
            format!("bot instructions must be at most {MAX_BOT_INSTRUCTIONS_CHARS} characters"),
        ));
    }
    Ok(raw.to_string())
}

pub(crate) fn normalize_optional_text(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

/// A bot's compactor model is a utility model: never a CLI engine.
pub(crate) fn validate_compactor_model(model: Option<&str>) -> Result<(), (&'static str, String)> {
    match model.map(str::trim).filter(|m| !m.is_empty()) {
        Some(model) => crate::utility_model::require_api_model(model, "Compaction")
            .map_err(|error| ("invalid_compactor_model", error.to_string())),
        None => Ok(()),
    }
}

pub(crate) fn validate_keep_recent_turns(value: i64) -> Result<i64, (&'static str, String)> {
    if !(MIN_KEEP_RECENT_TURNS..=MAX_KEEP_RECENT_TURNS).contains(&value) {
        return Err((
            "invalid_keep_recent_turns",
            format!(
                "keep_recent_turns must be between {MIN_KEEP_RECENT_TURNS} and {MAX_KEEP_RECENT_TURNS}"
            ),
        ));
    }
    Ok(value)
}

pub(crate) fn validate_auto_compact_tokens(value: i64) -> Result<Option<i64>, (&'static str, String)> {
    if value < 0 {
        return Err((
            "invalid_auto_compact_tokens",
            "auto_compact_tokens must be >= 0".to_string(),
        ));
    }
    Ok((value > 0).then_some(value))
}

pub(crate) fn build_bot_view(
    state: &AppState,
    bot: BotRecord,
    stats_map: &std::collections::HashMap<mahcode_core::SessionId, crate::SessionMessageStats>,
) -> BotView {
    let session = state.db.get_session(&bot.session_id).ok().flatten();
    let status = session
        .as_ref()
        .map(|s| s.status)
        .unwrap_or(SessionStatus::Idle);
    let compacting = crate::bot_compactor::is_compacting(&bot.session_id);
    let summarizing = crate::migration_state::active_migration(state, &bot.session_id).is_some();
    let unread = session.as_ref().is_some_and(|s| s.unread);
    let selected_model = session.as_ref().and_then(|s| s.selected_model.clone());
    let attention = session_attention_for(state, bot.session_id);
    let raw_context_tokens = stats_map
        .get(&bot.session_id)
        .and_then(|s| s.context_tokens);
    let managed_session_count = state
        .db
        .count_managed_sessions_for_bot(&bot.session_id)
        .unwrap_or(0);
    let schedule_count = state.db.count_schedules_for_bot(&bot.id).unwrap_or(0);
    let latest_checkpoint = state
        .db
        .latest_bot_checkpoint(&bot.session_id)
        .ok()
        .flatten();
    let last_read_ms = session
        .as_ref()
        .and_then(|s| s.last_read_at)
        .map(|t| t.timestamp_millis());
    let compacted_since_read = latest_checkpoint
        .as_ref()
        .is_some_and(|cp| last_read_ms.is_none_or(|read_ms| cp.created_at > read_ms));
    let context_tokens = latest_checkpoint
        .as_ref()
        .map_or(raw_context_tokens, |cp| {
            crate::bot_compactor::effective_context_tokens_for_checkpoint(
                state,
                cp,
                raw_context_tokens,
            )
        });
    let telegram = state.db.bot_telegram(&bot.id).unwrap_or_default();
    let folder = (bot.kind == BotKind::Personal)
        .then(|| state.db.get_project_by_id(&bot.project_id).ok().flatten())
        .flatten()
        .map(|project| project.path);
    let private = (bot.kind == BotKind::Personal)
        .then(|| state.db.is_private_bot(&bot.id).unwrap_or(true));
    let private_notice_pending = private == Some(true)
        && state.db.told(&bot.id).unwrap_or_default().iter().any(|t| t.private_due);
    let quota_blocked = session
        .as_ref()
        .and_then(|s| s.quota_blocked.clone())
        .or_else(|| {
            state
                .db
                .list_bot_session_scope(&bot.session_id)
                .ok()?
                .into_iter()
                .filter(|s| s.id != bot.session_id && s.status == SessionStatus::Faulted)
                .filter_map(|s| s.quota_blocked)
                .max_by(|a, b| a.hit_at.cmp(&b.hit_at))
        });
    BotView {
        utility: state.db.bot_section(&bot.id).unwrap_or(Section::Private),
        belongs_to: state.db.bot_owner(&bot.id).unwrap_or_default(),
        access_waiting: state.db.waiting_access_count(&bot.id).unwrap_or_default(),
        private,
        private_notice_pending,
        folder,
        telegram_enabled: telegram.enabled,
        telegram_important: telegram.important,
        telegram_emoji: telegram.emoji,
        telegram_default_emoji: crate::telegram::bot_settings::default_emoji(&bot.icon),
        bot,
        status,
        compacting,
        summarizing,
        unread,
        compacted_since_read,
        attention,
        context_tokens,
        selected_model,
        managed_session_count,
        schedule_count,
        latest_checkpoint,
        quota_blocked,
    }
}

fn list_bots_response(state: &AppState, project_id: Option<&str>) -> Response {
    let bots = match state.db.list_bots(project_id) {
        Ok(rows) => rows,
        Err(err) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string()),
    };
    let stats_map = state.db.session_message_stats().unwrap_or_default();
    let views: Vec<BotView> = bots
        .into_iter()
        .map(|bot| build_bot_view(state, bot, &stats_map))
        .collect();
    (StatusCode::OK, Json(views)).into_response()
}

pub async fn list_bots(
    State(state): State<AppState>,
    Query(query): Query<ListBotsQuery>,
) -> Response {
    list_bots_response(&state, query.project_id.as_deref())
}

pub async fn list_project_bots(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Response {
    match state.db.get_project_by_id(&project_id) {
        Ok(Some(_)) => list_bots_response(&state, Some(&project_id)),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "project_not_found", "project not found"),
        Err(err) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string()),
    }
}

pub async fn create_bot(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Json(req): Json<CreateBotRequest>,
) -> Response {
    let project = match state.db.get_project_by_id(&project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "project_not_found", "project not found"),
        Err(err) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    };
    if state.db.is_personal_project(&project_id).unwrap_or(true) {
        return err_resp(
            StatusCode::UNPROCESSABLE_ENTITY,
            "personal_project",
            "that folder belongs to a personal bot",
        );
    }
    create_bot_in(&state, &project, req, None)
}

/// Personal-bot values of a new bot: its switches and whether mahcode made the
/// folder.
pub(crate) type PersonalSetup = Option<(BotPermissions, bool)>;

/// Create a bot and its session in `project`.
pub(crate) fn create_bot_in(
    state: &AppState,
    project: &ProjectRecord,
    req: CreateBotRequest,
    personal: PersonalSetup,
) -> Response {
    if let Err((code, msg)) = validate_compactor_model(req.compactor_model.as_deref()) {
        return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg);
    }
    let name = match validate_name(&req.name) {
        Ok(v) => v,
        Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
    };
    let description = match validate_description(req.description.as_deref().unwrap_or_default()) {
        Ok(v) => v,
        Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
    };
    let icon = match req.icon.as_deref() {
        Some(raw) => match validate_badge_field(raw, "icon", "invalid_icon") {
            Ok(v) => v,
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => DEFAULT_BOT_ICON.to_string(),
    };
    let color = match req.color.as_deref() {
        Some(raw) => match validate_badge_field(raw, "color", "invalid_color") {
            Ok(v) => v,
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => DEFAULT_BOT_COLOR.to_string(),
    };
    let instructions = match req.instructions.as_deref() {
        Some(raw) => match validate_instructions(raw) {
            Ok(v) => v,
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => String::new(),
    };
    let keep_recent_turns = match req.keep_recent_turns {
        Some(v) => match validate_keep_recent_turns(v) {
            Ok(valid) => valid,
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => DEFAULT_KEEP_RECENT_TURNS,
    };
    let auto_compact_tokens = match req.auto_compact_tokens {
        Some(v) => match validate_auto_compact_tokens(v) {
            Ok(valid) => valid,
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None if personal.is_some() => {
            Some(crate::personal::home::compact_tokens(state, req.model.as_deref()))
        }
        None => Some(DEFAULT_AUTO_COMPACT_TOKENS),
    };

    let session = match create_session_in_project(
        state,
        NewSession {
            project,
            agent: "Code",
            title: Some(name.clone()),
            model: req.model,
            ttl_seconds: None,
            automation_id: None,
            owner_session_id: None,
            hidden: false,
        },
    ) {
        Ok(session) => session,
        Err(err) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    };

    let kind = if personal.is_some() {
        BotKind::Personal
    } else {
        BotKind::Project
    };
    let section = req
        .utility
        .unwrap_or_else(|| crate::routes_utility_models::default_section(state, kind));
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: Uuid::new_v4().to_string(),
        project_id: project.id.clone(),
        session_id: session.id,
        name,
        description,
        icon,
        color,
        instructions,
        compactor_model: normalize_optional_text(req.compactor_model),
        compactor_prompt: normalize_optional_text(req.compactor_prompt),
        auto_compact_tokens,
        auto_compact_on_idle: req.auto_compact_on_idle.unwrap_or(true),
        keep_recent_turns,
        context_enabled: req.context_enabled.unwrap_or(true),
        quota_resume_enabled: req.quota_resume_enabled.unwrap_or(true),
        kind,
        permissions: personal.map(|(permissions, _)| permissions.normalized()),
        folder_created: personal.is_some_and(|(_, created)| created),
        created_at: now,
        updated_at: now,
    };

    if let Err(err) = state
        .db
        .insert_bot(&bot)
        .and_then(|()| state.db.set_bot_section(&bot.id, section))
    {
        let _ = state.db.delete_bot(&bot.id);
        let _ = state.db.delete_session(&session.id);
        let _ = state.event_bus.publish(SystemEvent::SessionDeleted {
            session_id: session.id,
        });
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
    }

    crate::avatar3d::prefetch(&bot.icon);
    let stats_map = state.db.session_message_stats().unwrap_or_default();
    let view = build_bot_view(state, bot, &stats_map);
    (StatusCode::CREATED, Json(view)).into_response()
}

pub async fn get_bot(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(bot)) => bot,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found"),
        Err(err) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    };
    let stats_map = state.db.session_message_stats().unwrap_or_default();
    (StatusCode::OK, Json(build_bot_view(&state, bot, &stats_map))).into_response()
}

pub async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotRequest>,
) -> Response {
    // An unchanged stored value is left alone, so other settings stay editable.
    let stored = state.db.get_bot(&id).ok().flatten().and_then(|bot| bot.compactor_model);
    let compactor = req.compactor_model.as_ref().and_then(|m| m.as_deref());
    if compactor != stored.as_deref()
        && let Err((code, msg)) = validate_compactor_model(compactor)
    {
        return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg);
    }
    let name = match req.name {
        Some(raw) => match validate_name(&raw) {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => None,
    };
    let description = match req.description {
        Some(raw) => match validate_description(&raw) {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => None,
    };
    let icon = match req.icon {
        Some(raw) => match validate_badge_field(&raw, "icon", "invalid_icon") {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => None,
    };
    let color = match req.color {
        Some(raw) => match validate_badge_field(&raw, "color", "invalid_color") {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => None,
    };
    let instructions = match req.instructions {
        Some(raw) => match validate_instructions(&raw) {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => None,
    };
    let keep_recent_turns = match req.keep_recent_turns {
        Some(v) => match validate_keep_recent_turns(v) {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        None => None,
    };
    let auto_compact_tokens = match req.auto_compact_tokens {
        Some(Some(v)) => match validate_auto_compact_tokens(v) {
            Ok(valid) => Some(valid),
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        },
        other => other,
    };

    let telegram_emoji = match req.telegram_emoji.as_deref() {
        Some(raw) => match crate::telegram::bot_settings::validate_emoji(raw) {
            Ok(valid) => Some(valid),
            Err(msg) => {
                return err_resp(StatusCode::UNPROCESSABLE_ENTITY, "invalid_telegram_emoji", msg);
            }
        },
        None => None,
    };

    let telegram_change = req.telegram_enabled.is_some()
        || req.telegram_important.is_some()
        || telegram_emoji.is_some();
    if telegram_change
        && state.db.get_bot(&id).ok().flatten().is_some_and(|b| b.kind == BotKind::Personal)
    {
        return err_resp(
            StatusCode::UNPROCESSABLE_ENTITY,
            "personal_bot",
            "personal bots are not on the owner's Telegram bot",
        );
    }

    let belongs_to = match req.belongs_to.as_deref() {
        Some(raw) => match crate::personal::messages::validate_owner(raw) {
            Ok(valid) => Some(valid),
            Err(msg) => {
                return err_resp(StatusCode::UNPROCESSABLE_ENTITY, "invalid_belongs_to", msg);
            }
        },
        None => None,
    };

    let was_unlocked = state.db.get_bot(&id).ok().flatten().is_some_and(|b| {
        b.kind == BotKind::Personal && !b.permissions.unwrap_or_default().locked()
    });
    let patch = BotPatch {
        permissions: req.permissions,
        name: name.clone(),
        description,
        icon,
        color,
        instructions,
        compactor_model: req.compactor_model.map(normalize_optional_text),
        compactor_prompt: req.compactor_prompt.map(normalize_optional_text),
        auto_compact_tokens,
        auto_compact_on_idle: req.auto_compact_on_idle,
        keep_recent_turns,
        context_enabled: req.context_enabled,
        quota_resume_enabled: req.quota_resume_enabled,
    };

    if let Some(icon) = &patch.icon {
        crate::avatar3d::prefetch(icon);
    }
    if let Some(section) = req.utility
        && let Err(err) = state.db.set_bot_section(&id, section)
    {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
    }
    let updated = match state.db.update_bot(&id, &patch) {
        Ok(Some(bot)) => bot,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found"),
        Err(err) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    };

    if let Some(owner) = &belongs_to
        && updated.kind == BotKind::Personal
        && let Err(err) = state.db.set_bot_owner(&updated.id, owner)
    {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
    }

    if was_unlocked && updated.permissions.unwrap_or_default().locked() {
        crate::personal::policy::stop_processes(&state, &updated.id);
    }

    if telegram_change {
        let saved = state.db.bot_telegram(&updated.id).and_then(|mut telegram| {
            telegram.enabled = req.telegram_enabled.unwrap_or(telegram.enabled);
            telegram.important = req.telegram_important.unwrap_or(telegram.important);
            if let Some(emoji) = telegram_emoji {
                telegram.emoji = emoji;
            }
            state.db.set_bot_telegram(&updated.id, &telegram)
        });
        if let Err(err) = saved {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    }

    if let Some(new_name) = name {
        let _ = state
            .db
            .update_session_title(&updated.session_id, Some(new_name));
    }

    let stats_map = state.db.session_message_stats().unwrap_or_default();
    (
        StatusCode::OK,
        Json(build_bot_view(&state, updated, &stats_map)),
    )
        .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteBotQuery {
    /// Also delete a personal bot's folder, when mahcode made it.
    #[serde(default)]
    pub delete_folder: bool,
}

pub async fn delete_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<DeleteBotQuery>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(bot)) => bot,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found"),
        Err(err) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    };

    if bot.kind == BotKind::Personal {
        return crate::personal::routes::delete(&state, &bot, query.delete_folder).await;
    }

    match delete_idle_session_tree(&state, bot.session_id).await {
        Ok(_) | Err(ServerError::NotFoundSession(_)) => {}
        Err(ServerError::RunningSession(_)) => {
            return err_resp(
                StatusCode::CONFLICT,
                "bot_running",
                "cannot delete a bot while its session is running",
            );
        }
        Err(err) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", err.to_string());
        }
    }

    if let Err(err) = state.db.delete_schedules_for_bot(&id) {
        tracing::warn!(bot_id = %id, error = %err, "failed to delete bot-targeted schedules");
    }
    let _ = state.db.delete_bot(&id);

    (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response()
}

pub async fn compact_bot(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    // Its own task: a client that stops waiting must not abandon the compaction.
    let task =
        tokio::spawn(async move { crate::bot_compactor::compact_bot_session(&state, &id).await });
    let outcome = task
        .await
        .unwrap_or_else(|e| Err(ServerError::Io(std::io::Error::other(e))));
    match outcome {
        Ok(outcome) => (StatusCode::OK, Json(outcome)).into_response(),
        Err(ServerError::NotFoundBot(_)) => {
            err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found")
        }
        Err(ServerError::RunningSession(_)) => err_resp(
            StatusCode::CONFLICT,
            "bot_running",
            "cannot compact a bot while its session is running",
        ),
        Err(error @ ServerError::UtilityModelNeeded(_)) => error.into_response(),
        Err(ServerError::BadRequest(msg) | ServerError::UtilityModel(msg)) => {
            err_resp(StatusCode::BAD_REQUEST, "compaction_failed", msg)
        }
        Err(err) => err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            err.to_string(),
        ),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/bots", get(list_bots))
        .route(
            "/api/projects/{project_id}/bots",
            get(list_project_bots).post(create_bot),
        )
        .route(
            "/api/bots/{id}",
            get(get_bot).patch(update_bot).delete(delete_bot),
        )
        .route("/api/bots/{id}/compact", post(compact_bot))
        .route("/api/bots/{id}/fork", post(crate::bot_fork::fork_bot))
        .route("/api/bots/{id}/private", axum::routing::put(crate::privacy::switch::put_private))
        .merge(crate::routes_bot_context::router())
        .merge(crate::routes_mailbox::router())
        .merge(crate::personal::routes::router())
        .merge(crate::avatar3d::routes::router())
}
