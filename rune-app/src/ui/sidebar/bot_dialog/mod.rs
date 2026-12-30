//! The bot dialog, following `frontend/src/components/bots/CreateBotDialog.tsx`: a new project
//! bot, a new personal bot, or a fork of one. The same fields, defaults, limits, rules and
//! requests. `view.rs` draws it, `parts.rs` holds the larger fields, `actions.rs` moves it.

mod actions;
mod parts;
mod rules;
mod view;

use std::collections::BTreeMap;

use rune::TextEdit;

pub use actions::picker;
use rules::clamp_chars;
use rules::is_native;
pub use rules::{format_fork_bot_name, format_tokens, is_free_model, records_text, snap_tokens};
pub use view::dialog;

use super::super::kit;
use crate::model::api::ForkBotRequest;
use crate::model::overview::types::UtilityModels;
use crate::model::types::{Bot, Model, PermissionInfo};

pub const DIALOG_KEY: &str = "fork-bot-dialog";
pub const MODEL_KEY: &str = "fork-model";
pub const UTILITY_MODEL_KEY: &str = "fork-utility-model";
pub const MAX_BOT_NAME_CHARS: usize = 48;
pub const MAX_DESCRIPTION_CHARS: usize = 160;
pub const MAX_BELONGS_TO_CHARS: usize = 40;
const FORK_SUFFIX: &str = " (fork)";
pub const DEFAULT_AUTO_COMPACT_TOKENS: u64 = 300_000;
pub const PERSONAL_AUTO_COMPACT_TOKENS: u64 = 200_000;
pub const AUTO_COMPACT_MIN: u64 = 100_000;
pub const AUTO_COMPACT_MAX: u64 = 900_000;
pub const AUTO_COMPACT_STEP: u64 = 50_000;

pub const GENERAL: &str = "general";
pub const PRIVATE: &str = "private";

/// Which avatars the picker shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarTab {
    #[default]
    All,
    Robots,
    Animals,
    Characters,
}

/// Which field the model picker chooses for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picking {
    Model,
    Utility,
}

/// What the dialog makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Fork { bot_id: String },
    Project { project_id: String },
    Personal,
}

#[derive(Clone, Debug)]
pub struct BotDialog {
    pub mode: Mode,
    /// Names the request in flight; a reply for any other changes nothing.
    pub ticket: u64,
    pub project_label: Option<String>,
    pub personal: bool,
    pub name: TextEdit,
    pub belongs_to: TextEdit,
    pub description: TextEdit,
    pub icon: String,
    pub color: String,
    pub instructions: TextEdit,
    pub model: String,
    pub auto_compact_tokens: u64,
    /// A new personal bot's threshold is sent only once moved, so the daemon can fit it
    /// to the model.
    pub threshold_moved: bool,
    pub auto_compact_on_idle: bool,
    pub keep_context: bool,
    pub quota_resume_enabled: bool,
    /// False when the daemon predates the reminder.
    pub quota_supported: bool,
    /// `None` until picked, so the source's section holds.
    pub picked_utility: Option<String>,
    /// `None` until touched, so the fork keeps the source's own model.
    pub picked_own: Option<Option<String>>,
    pub source_utility: Option<String>,
    pub source_own: Option<String>,
    /// `None` makes a new folder; otherwise the path of an existing one.
    pub folder: Option<TextEdit>,
    /// The switches, once one is touched.
    pub chosen: Option<BTreeMap<String, bool>>,
    pub source_permissions: BTreeMap<String, bool>,
    pub permissions: Vec<PermissionInfo>,
    pub permissions_error: Option<String>,
    pub asking_unlock: bool,
    pub avatar_tab: AvatarTab,
    pub picking: Picking,
    /// What the utility model picker offers.
    offered: Vec<Model>,
    pub pending: bool,
    pub error: Option<String>,
}

impl BotDialog {
    /// An empty form for a new bot: the first avatar, purple, and every switch on.
    fn blank(mode: Mode, personal: bool, project_label: Option<String>) -> Self {
        Self {
            mode,
            ticket: 0,
            project_label,
            personal,
            name: TextEdit::default(),
            belongs_to: TextEdit::default(),
            description: TextEdit::default(),
            icon: kit::avatar::robot_icon(0),
            color: "purple".to_owned(),
            instructions: TextEdit::default(),
            model: String::new(),
            auto_compact_tokens: if personal {
                PERSONAL_AUTO_COMPACT_TOKENS
            } else {
                DEFAULT_AUTO_COMPACT_TOKENS
            },
            threshold_moved: false,
            auto_compact_on_idle: true,
            keep_context: true,
            quota_resume_enabled: true,
            quota_supported: true,
            picked_utility: None,
            picked_own: None,
            source_utility: None,
            source_own: None,
            folder: None,
            chosen: None,
            source_permissions: BTreeMap::new(),
            permissions: Vec::new(),
            permissions_error: None,
            asking_unlock: false,
            avatar_tab: AvatarTab::default(),
            picking: Picking::Model,
            offered: Vec::new(),
            pending: false,
            error: None,
        }
    }

    pub fn new_project(project_id: &str, project_label: Option<String>) -> Self {
        let mode = Mode::Project {
            project_id: project_id.to_owned(),
        };
        Self::blank(mode, false, project_label)
    }

    pub fn new_personal() -> Self {
        Self::blank(Mode::Personal, true, None)
    }

    pub fn from_bot(bot: &Bot, project_label: Option<String>) -> Self {
        let mode = Mode::Fork {
            bot_id: bot.id.clone(),
        };
        let mut form = Self::blank(mode, bot.personal(), project_label);
        form.name = TextEdit::new(format_fork_bot_name(&bot.name));
        if form.personal {
            form.belongs_to = TextEdit::new(bot.belongs_to.clone());
        }
        form.description = TextEdit::new(bot.description.clone());
        if !bot.icon.is_empty() {
            form.icon = bot.icon.clone();
        }
        if !bot.color.is_empty() {
            form.color = bot.color.clone();
        }
        form.instructions = TextEdit::new(bot.details.instructions.clone());
        form.model = bot.selected_model.clone().unwrap_or_default();
        if let Some(tokens) = bot.details.auto_compact_tokens {
            form.auto_compact_tokens = tokens;
        }
        form.auto_compact_on_idle = bot.details.auto_compact_on_idle;
        form.keep_context = bot.details.context_enabled;
        form.quota_resume_enabled = bot.details.quota_resume_enabled.unwrap_or(true);
        form.source_utility = bot.details.utility.clone();
        form.source_own = bot.details.compactor_model.clone();
        form.source_permissions = bot.details.permissions.clone();
        form
    }

    pub fn forking(&self) -> bool {
        matches!(self.mode, Mode::Fork { .. })
    }

    pub fn can_submit(&self) -> bool {
        !self.name.text.trim().is_empty()
            && !self.pending
            && self
                .folder
                .as_ref()
                .is_none_or(|path| !path.text.trim().is_empty())
    }

    /// The utility section shown as selected.
    pub fn section(&self, saved: Option<&UtilityModels>) -> String {
        self.picked_utility
            .clone()
            .or_else(|| self.source_utility.clone())
            .or_else(|| {
                let saved = saved?;
                if self.personal {
                    saved.new_personal_bots.clone()
                } else {
                    saved.new_project_bots.clone()
                }
            })
            .unwrap_or_else(|| GENERAL.to_owned())
    }

    /// The bot's own utility model; `None` uses the section's.
    pub fn own_model(&self) -> Option<&str> {
        match &self.picked_own {
            Some(picked) => picked.as_deref(),
            None => self.source_own.as_deref(),
        }
    }

    pub fn pick_section(&mut self, section: &str) {
        self.picked_utility = Some(section.to_owned());
        // The source's own model belongs to its section; any other starts at the default.
        let sources = self.source_utility.as_deref().unwrap_or(GENERAL);
        self.picked_own = (section != sources).then_some(None);
    }

    /// The switches as shown: the person's, else the source's, else the daemon's defaults.
    pub fn switches(&self) -> BTreeMap<String, bool> {
        if let Some(chosen) = &self.chosen {
            return chosen.clone();
        }
        if !self.source_permissions.is_empty() {
            return self.source_permissions.clone();
        }
        self.permissions
            .iter()
            .map(|item| (item.key.clone(), item.default))
            .collect()
    }

    /// Flips one switch; switching off another's requirement switches that off too.
    pub fn toggle_permission(&mut self, key: &str, on: bool) {
        let mut next = self.switches();
        next.insert(key.to_owned(), on);
        if !on {
            for item in &self.permissions {
                if item.requires.as_deref() == Some(key) {
                    next.insert(item.key.clone(), false);
                }
            }
        }
        self.chosen = Some(next);
    }

    pub fn to_request(&self) -> ForkBotRequest {
        let trimmed = |s: &str| {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        };
        let compactor_model = match &self.picked_own {
            Some(Some(model)) if !model.is_empty() => Some(model.clone()),
            // Empty clears the model the fork would otherwise copy.
            Some(None) if self.source_own.is_some() => Some(String::new()),
            _ => None,
        };
        let permissions = self.chosen.clone().or_else(|| {
            (!self.source_permissions.is_empty()).then(|| self.source_permissions.clone())
        });
        ForkBotRequest {
            name: self.name.text.trim().to_owned(),
            description: trimmed(&self.description.text),
            icon: Some(self.icon.clone()),
            color: Some(self.color.clone()),
            instructions: trimmed(&self.instructions.text),
            model: trimmed(&self.model),
            compactor_model,
            auto_compact_tokens: (self.forking() || !self.personal || self.threshold_moved)
                .then_some(self.auto_compact_tokens),
            auto_compact_on_idle: Some(self.auto_compact_on_idle),
            context_enabled: Some(self.keep_context),
            quota_resume_enabled: self.quota_supported.then_some(self.quota_resume_enabled),
            utility: self.picked_utility.clone(),
            belongs_to: self
                .personal
                .then(|| trimmed(&self.belongs_to.text))
                .flatten(),
            folder: self
                .folder
                .as_ref()
                .filter(|_| self.personal)
                .map(|path| path.text.trim().to_owned()),
            permissions: permissions.filter(|_| self.personal),
        }
    }
}
