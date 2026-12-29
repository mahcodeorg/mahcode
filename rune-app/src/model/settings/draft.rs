//! Draft state for editing a bot's settings: dirty detection, validation, minimal PATCH body
//! containing **only changed fields**, and live sync from daemon updates without overwriting
//! fields the user has edited.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::types::PermissionInfo;
use crate::model::types::Bot;

pub const DEFAULT_AUTO_COMPACT_TOKENS: u64 = 300_000;
pub const AUTO_COMPACT_MIN: u64 = 100_000;
pub const AUTO_COMPACT_MAX: u64 = 900_000;
pub const AUTO_COMPACT_STEP: u64 = 50_000;

pub const PERMISSION_KEYS: &[&str] = &[
    "files",
    "files_elsewhere",
    "commands",
    "web",
    "browser",
    "schedules",
    "memory",
    "mahcode",
    "mcp",
];

/// Clamp and snap an auto-compact token threshold to the 100k–900k slider grid (50k steps).
pub fn snap_auto_compact_tokens(value: Option<u64>) -> u64 {
    let Some(v) = value.filter(|&v| v > 0) else {
        return DEFAULT_AUTO_COMPACT_TOKENS;
    };
    let clamped = v.clamp(AUTO_COMPACT_MIN, AUTO_COMPACT_MAX);
    let steps = (clamped as f64 / AUTO_COMPACT_STEP as f64).round() as u64;
    (steps * AUTO_COMPACT_STEP).clamp(AUTO_COMPACT_MIN, AUTO_COMPACT_MAX)
}

/// Collapse runs of whitespace to single spaces and trim, matching the web's description handling.
pub fn normalize_description(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse and clamp keep-recent-turns to 1..=20, falling back to `fallback` when invalid.
pub fn normalize_turns(raw: &str, fallback: u32) -> u32 {
    match raw.trim().parse::<i64>() {
        Ok(n) => n.clamp(1, 20) as u32,
        Err(_) => fallback,
    }
}

/// Whether two permission maps agree on every known permission key.
pub fn same_permissions(a: &BTreeMap<String, bool>, b: &BTreeMap<String, bool>) -> bool {
    PERMISSION_KEYS
        .iter()
        .all(|key| a.get(*key).copied().unwrap_or(false) == b.get(*key).copied().unwrap_or(false))
}

/// Whether a personal bot is locked to its own folder.
pub fn is_locked(perms: &BTreeMap<String, bool>) -> bool {
    !(perms.get("files").copied().unwrap_or(false)
        && perms.get("files_elsewhere").copied().unwrap_or(false))
}

/// Flip one permission switch; switching off another's requirement switches that off too.
pub fn toggle_permission(
    current: &BTreeMap<String, bool>,
    items: &[PermissionInfo],
    key: &str,
    on: bool,
) -> BTreeMap<String, bool> {
    let mut next = current.clone();
    next.insert(key.to_owned(), on);
    if !on {
        for item in items {
            if item.requires.as_deref() == Some(key) {
                next.insert(item.key.clone(), false);
            }
        }
    }
    next
}

/// Default permission map from the daemon's `GET /api/bot-permissions`.
pub fn default_permissions(items: &[PermissionInfo]) -> BTreeMap<String, bool> {
    items
        .iter()
        .map(|item| (item.key.clone(), item.default))
        .collect()
}

/// Free tiers known to record text. Mirrors `utilityNotes.ts`.
pub fn records_text(model: &str) -> bool {
    if model.starts_with("kilo/") {
        let base = model.split('#').next().unwrap_or(model);
        return base.ends_with(":free")
            || base.ends_with("/free")
            || base.ends_with("-free")
            || base.ends_with("-contributor");
    }
    model.starts_with("opencode-free/")
        || (model.starts_with("opencode/") && model.ends_with("-free"))
}

/// False for models of an agent engine, which cannot do utility work. Mirrors `isNativeModel`.
pub fn is_native_model(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    !matches!(
        lower.split_once('/').map(|(provider, _)| provider),
        Some("antigravity" | "agy" | "claude-code" | "claude-cli" | "codex" | "codex-cli")
    )
}

/// Heuristic for free models reached through any gateway. Mirrors `utilityNotes.ts`.
pub fn is_free_model(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    if lower.contains("big-pickle") {
        return true;
    }
    let bytes = lower.as_bytes();
    for i in 0..bytes.len() {
        if matches!(bytes[i], b':' | b'/' | b'-') && lower[i + 1..].starts_with("free") {
            let after = bytes.get(i + 5).copied();
            if !after.is_some_and(|b| b.is_ascii_alphanumeric()) {
                return true;
            }
        }
    }
    false
}

/// Snapshot of the saved bot values a draft is compared against.
#[derive(Clone, Debug, PartialEq)]
pub struct BotDraft {
    pub bot_id: String,
    pub personal: bool,
    pub quota_resume_supported: bool,
    pub telegram_supported: bool,

    // Last known saved values from the daemon
    saved_name: String,
    saved_description: String,
    saved_belongs_to: String,
    saved_icon: String,
    saved_instructions: String,
    saved_compactor_model: Option<String>,
    saved_utility: String,
    saved_auto_compact_tokens: Option<u64>,
    saved_auto_compact_on_idle: bool,
    saved_context_enabled: bool,
    saved_quota_resume_enabled: bool,
    saved_keep_recent_turns: u32,
    saved_telegram_enabled: bool,
    saved_telegram_important: bool,
    saved_telegram_emoji: String,
    saved_permissions: BTreeMap<String, bool>,

    // Editable draft values
    pub name: String,
    pub description: String,
    pub belongs_to: String,
    pub icon: String,
    pub instructions: String,
    pub compactor_model: Option<String>,
    pub utility: String,
    pub auto_compact_tokens: u64,
    /// True once the user moves the threshold slider; prevents `None` -> default 300k from making
    /// an untouched bot look dirty on open.
    pub auto_compact_edited: bool,
    pub auto_compact_on_idle: bool,
    pub context_enabled: bool,
    pub quota_resume_enabled: bool,
    pub keep_recent_turns: String,
    pub telegram_enabled: bool,
    pub telegram_important: bool,
    pub telegram_emoji: String,
    pub permissions: BTreeMap<String, bool>,
}

impl BotDraft {
    pub fn from_bot(bot: &Bot) -> BotDraft {
        let personal = bot.personal();
        let utility = bot
            .details
            .utility
            .clone()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "general".to_owned());
        let saved_tokens = bot.details.auto_compact_tokens.filter(|&v| v > 0);
        let tokens = saved_tokens.unwrap_or_else(|| snap_auto_compact_tokens(None));
        let turns = if bot.details.keep_recent_turns == 0 {
            3
        } else {
            bot.details.keep_recent_turns
        };
        let quota_resume_supported = bot.details.quota_resume_enabled.is_some();
        let telegram_supported = !personal && bot.details.telegram_enabled.is_some();
        BotDraft {
            bot_id: bot.id.clone(),
            personal,
            quota_resume_supported,
            telegram_supported,

            saved_name: bot.name.clone(),
            saved_description: bot.description.clone(),
            saved_belongs_to: bot.belongs_to.clone(),
            saved_icon: bot.icon.clone(),
            saved_instructions: bot.details.instructions.clone(),
            saved_compactor_model: bot.details.compactor_model.clone(),
            saved_utility: utility.clone(),
            saved_auto_compact_tokens: saved_tokens,
            saved_auto_compact_on_idle: bot.details.auto_compact_on_idle,
            saved_context_enabled: bot.details.context_enabled,
            saved_quota_resume_enabled: bot.details.quota_resume_enabled.unwrap_or(false),
            saved_keep_recent_turns: turns,
            saved_telegram_enabled: bot.details.telegram_enabled.unwrap_or(false),
            saved_telegram_important: bot.details.telegram_important.unwrap_or(false),
            saved_telegram_emoji: bot.details.telegram_emoji.clone(),
            saved_permissions: bot.details.permissions.clone(),

            name: bot.name.clone(),
            description: bot.description.clone(),
            belongs_to: bot.belongs_to.clone(),
            icon: bot.icon.clone(),
            instructions: bot.details.instructions.clone(),
            compactor_model: bot.details.compactor_model.clone(),
            utility,
            auto_compact_tokens: tokens,
            auto_compact_edited: false,
            auto_compact_on_idle: bot.details.auto_compact_on_idle,
            context_enabled: bot.details.context_enabled,
            quota_resume_enabled: bot.details.quota_resume_enabled.unwrap_or(false),
            keep_recent_turns: turns.to_string(),
            telegram_enabled: bot.details.telegram_enabled.unwrap_or(false),
            telegram_important: bot.details.telegram_important.unwrap_or(false),
            telegram_emoji: bot.details.telegram_emoji.clone(),
            permissions: bot.details.permissions.clone(),
        }
    }

    /// Switches utility section (`general` or `private`). A bot's own model belongs to its saved
    /// section; picking the other section resets the own model to `None` (default).
    pub fn pick_utility_section(&mut self, next: &str) {
        self.utility = next.to_owned();
        if next == self.saved_utility {
            self.compactor_model = self.saved_compactor_model.clone();
        } else {
            self.compactor_model = None;
        }
    }

    pub fn saved_utility(&self) -> &str {
        &self.saved_utility
    }

    pub fn saved_name(&self) -> &str {
        &self.saved_name
    }

    /// Gives a bot without stored switches the daemon's defaults, without making it dirty.
    pub fn adopt_default_permissions(&mut self, items: &[PermissionInfo]) {
        if self.personal && self.saved_permissions.is_empty() && self.permissions.is_empty() {
            self.saved_permissions = default_permissions(items);
            self.permissions = self.saved_permissions.clone();
        }
    }

    /// Validates the draft; returns `Some(message)` if saving must be blocked.
    pub fn validation_error(&self) -> Option<&'static str> {
        if self.name.trim().is_empty() {
            return Some("Bot name cannot be empty.");
        }
        None
    }

    /// Returns a JSON PATCH object containing **only the fields that actually changed**.
    pub fn patch_json(&self) -> Value {
        let mut map = Map::new();

        let trimmed_name = self.name.trim();
        if trimmed_name != self.saved_name {
            map.insert("name".into(), Value::String(trimmed_name.to_owned()));
        }

        let norm_desc = normalize_description(&self.description);
        if norm_desc != self.saved_description {
            map.insert("description".into(), Value::String(norm_desc));
        }

        if self.personal {
            let trimmed_owner = self.belongs_to.trim();
            if trimmed_owner != self.saved_belongs_to {
                map.insert("belongs_to".into(), Value::String(trimmed_owner.to_owned()));
            }
        }

        if self.icon != self.saved_icon {
            map.insert("icon".into(), Value::String(self.icon.clone()));
        }

        if self.instructions != self.saved_instructions {
            map.insert(
                "instructions".into(),
                Value::String(self.instructions.clone()),
            );
        }

        let norm_compactor = self
            .compactor_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let saved_compactor = self
            .saved_compactor_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if norm_compactor != saved_compactor {
            map.insert(
                "compactor_model".into(),
                match norm_compactor {
                    Some(m) => Value::String(m.to_owned()),
                    None => Value::Null,
                },
            );
        }

        if self.utility != self.saved_utility {
            map.insert("utility".into(), Value::String(self.utility.clone()));
        }

        let norm_tokens = (self.auto_compact_tokens > 0).then_some(self.auto_compact_tokens);
        if (self.auto_compact_edited || self.saved_auto_compact_tokens.is_some())
            && norm_tokens != self.saved_auto_compact_tokens
        {
            map.insert(
                "auto_compact_tokens".into(),
                match norm_tokens {
                    Some(t) => Value::Number(t.into()),
                    None => Value::Null,
                },
            );
        }

        if self.auto_compact_on_idle != self.saved_auto_compact_on_idle {
            map.insert(
                "auto_compact_on_idle".into(),
                Value::Bool(self.auto_compact_on_idle),
            );
        }

        if self.context_enabled != self.saved_context_enabled {
            map.insert("context_enabled".into(), Value::Bool(self.context_enabled));
        }

        if self.quota_resume_supported
            && self.quota_resume_enabled != self.saved_quota_resume_enabled
        {
            map.insert(
                "quota_resume_enabled".into(),
                Value::Bool(self.quota_resume_enabled),
            );
        }

        let norm_turns = normalize_turns(&self.keep_recent_turns, self.saved_keep_recent_turns);
        if norm_turns != self.saved_keep_recent_turns {
            map.insert("keep_recent_turns".into(), Value::Number(norm_turns.into()));
        }

        if self.personal && !same_permissions(&self.permissions, &self.saved_permissions) {
            let mut perms = Map::new();
            for key in PERMISSION_KEYS {
                if let Some(&v) = self.permissions.get(*key) {
                    perms.insert((*key).to_owned(), Value::Bool(v));
                }
            }
            map.insert("permissions".into(), Value::Object(perms));
        }

        if self.telegram_supported {
            if self.telegram_enabled != self.saved_telegram_enabled {
                map.insert(
                    "telegram_enabled".into(),
                    Value::Bool(self.telegram_enabled),
                );
            }
            if self.telegram_important != self.saved_telegram_important {
                map.insert(
                    "telegram_important".into(),
                    Value::Bool(self.telegram_important),
                );
            }
            let trimmed_emoji = self.telegram_emoji.trim();
            if trimmed_emoji != self.saved_telegram_emoji {
                map.insert(
                    "telegram_emoji".into(),
                    Value::String(trimmed_emoji.to_owned()),
                );
            }
        }

        Value::Object(map)
    }

    pub fn is_dirty(&self) -> bool {
        self.patch_json()
            .as_object()
            .is_some_and(|map| !map.is_empty())
    }

    pub fn can_save(&self) -> bool {
        self.validation_error().is_none() && self.is_dirty()
    }

    /// Updates saved baseline from a fresh `Bot` snapshot arriving from the daemon while the
    /// dialog is open: **untouched fields follow the daemon, edited fields stay**.
    pub fn sync_from_bot(&mut self, bot: &Bot) {
        if bot.id != self.bot_id {
            return;
        }
        let fresh = BotDraft::from_bot(bot);
        self.quota_resume_supported = fresh.quota_resume_supported;
        self.telegram_supported = fresh.telegram_supported;

        macro_rules! sync_field {
            ($saved:ident, $edit:ident) => {
                if self.$edit == self.$saved {
                    self.$edit = fresh.$saved.clone();
                }
                self.$saved = fresh.$saved;
            };
        }

        if self.name.trim() == self.saved_name {
            self.name = fresh.saved_name.clone();
        }
        self.saved_name = fresh.saved_name;

        if normalize_description(&self.description) == self.saved_description {
            self.description = fresh.saved_description.clone();
        }
        self.saved_description = fresh.saved_description;

        if self.belongs_to.trim() == self.saved_belongs_to {
            self.belongs_to = fresh.saved_belongs_to.clone();
        }
        self.saved_belongs_to = fresh.saved_belongs_to;

        sync_field!(saved_icon, icon);
        sync_field!(saved_instructions, instructions);
        sync_field!(saved_compactor_model, compactor_model);
        sync_field!(saved_utility, utility);

        if !self.auto_compact_edited {
            self.auto_compact_tokens = fresh
                .saved_auto_compact_tokens
                .unwrap_or_else(|| snap_auto_compact_tokens(None));
        }
        self.saved_auto_compact_tokens = fresh.saved_auto_compact_tokens;

        sync_field!(saved_auto_compact_on_idle, auto_compact_on_idle);
        sync_field!(saved_context_enabled, context_enabled);
        sync_field!(saved_quota_resume_enabled, quota_resume_enabled);

        if normalize_turns(&self.keep_recent_turns, self.saved_keep_recent_turns)
            == self.saved_keep_recent_turns
        {
            self.keep_recent_turns = fresh.saved_keep_recent_turns.to_string();
        }
        self.saved_keep_recent_turns = fresh.saved_keep_recent_turns;

        sync_field!(saved_telegram_enabled, telegram_enabled);
        sync_field!(saved_telegram_important, telegram_important);

        if self.telegram_emoji.trim() == self.saved_telegram_emoji {
            self.telegram_emoji = fresh.saved_telegram_emoji.clone();
        }
        self.saved_telegram_emoji = fresh.saved_telegram_emoji;

        if same_permissions(&self.permissions, &self.saved_permissions) {
            self.permissions = fresh.saved_permissions.clone();
        }
        self.saved_permissions = fresh.saved_permissions;
    }

    /// Resets the draft to match a saved bot (after a successful PATCH).
    pub fn reset_to_bot(&mut self, bot: &Bot) {
        *self = BotDraft::from_bot(bot);
    }
}
