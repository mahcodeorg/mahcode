//! The Fork bot dialog, following `frontend/src/components/bots/CreateBotDialog.tsx` in fork
//! mode: the same fields, defaults, limits, rules and request (`POST /api/bots/{id}/fork`).
//! `view.rs` draws it; `parts.rs` holds the larger fields.

mod parts;
mod view;

use std::collections::BTreeMap;

use rune::{El, TextEdit, Tx};

pub use view::dialog;

use super::super::kit::{self, Theme, picker};
use super::super::{Request, State};
use crate::model::api::ForkBotRequest;
use crate::model::overview::api::Want;
use crate::model::overview::types::UtilityModels;
use crate::model::picker::Catalog;
use crate::model::sidebar::api as sidebar_api;
use crate::model::sidebar::worker as sidebar_worker;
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

/// Builds `<name> (fork)` clamped to [`MAX_BOT_NAME_CHARS`] while preserving ` (fork)`.
pub fn format_fork_bot_name(source_name: &str) -> String {
    let trimmed = source_name.trim();
    let max_base = MAX_BOT_NAME_CHARS - FORK_SUFFIX.len();
    let base: String = trimmed.chars().take(max_base).collect();
    format!("{}{FORK_SUFFIX}", base.trim_end())
}

/// The nearest point of the slider's 100k–900k grid (`snapAutoCompactTokens`).
pub fn snap_tokens(tokens: u64) -> u64 {
    if tokens == 0 {
        return DEFAULT_AUTO_COMPACT_TOKENS;
    }
    let clamped = tokens.clamp(AUTO_COMPACT_MIN, AUTO_COMPACT_MAX);
    (clamped + AUTO_COMPACT_STEP / 2) / AUTO_COMPACT_STEP * AUTO_COMPACT_STEP
}

/// `250k`, `1.5M` (`formatTokenCount`).
pub fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{}k", (tokens + 500) / 1_000)
    } else {
        tokens.to_string()
    }
}

/// Free tiers known to record text (`utilityNotes.recordsText`).
pub fn records_text(model: &str) -> bool {
    let slug = model.split_once('#').map_or(
        model,
        |(slug, effort)| {
            if effort.contains('/') { model } else { slug }
        },
    );
    (model.starts_with("kilo/")
        && [":free", "/free", "-free", "-contributor"]
            .iter()
            .any(|end| slug.ends_with(end)))
        || model.starts_with("opencode-free/")
        || (model.starts_with("opencode/") && model.ends_with("-free"))
}

/// A free model by its id, whatever it comes through (`utilityNotes.isFreeModel`).
pub fn is_free_model(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    model.contains("big-pickle")
        || [":free", "/free", "-free"].iter().any(|mark| {
            model.match_indices(mark).any(|(at, _)| {
                !model[at + mark.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
            })
        })
}

/// A model of the daemon's own providers, not of another agent tool (`isNativeModel`).
fn is_native(model: &str) -> bool {
    let provider = model.split_once('/').map_or("", |(head, _)| head);
    ![
        "antigravity",
        "agy",
        "claude-code",
        "claude-cli",
        "codex",
        "codex-cli",
    ]
    .iter()
    .any(|engine| provider.eq_ignore_ascii_case(engine))
}

fn clamp_chars(edit: &mut TextEdit, max: usize) {
    if edit.text.chars().count() > max {
        let clamped: String = edit.text.chars().take(max).collect();
        *edit = TextEdit::new(clamped);
    }
}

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

#[derive(Clone, Debug)]
pub struct BotDialog {
    pub bot_id: String,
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
    pub fn from_bot(bot: &Bot, project_label: Option<String>) -> Self {
        let personal = bot.personal();
        let default_threshold = if personal {
            PERSONAL_AUTO_COMPACT_TOKENS
        } else {
            DEFAULT_AUTO_COMPACT_TOKENS
        };
        Self {
            bot_id: bot.id.clone(),
            project_label,
            personal,
            name: TextEdit::new(format_fork_bot_name(&bot.name)),
            belongs_to: TextEdit::new(if personal {
                bot.belongs_to.clone()
            } else {
                String::new()
            }),
            description: TextEdit::new(bot.description.clone()),
            icon: if bot.icon.is_empty() {
                kit::avatar::robot_icon(0)
            } else {
                bot.icon.clone()
            },
            color: if bot.color.is_empty() {
                "purple".to_owned()
            } else {
                bot.color.clone()
            },
            instructions: TextEdit::new(bot.details.instructions.clone()),
            model: bot.selected_model.clone().unwrap_or_default(),
            auto_compact_tokens: bot.details.auto_compact_tokens.unwrap_or(default_threshold),
            auto_compact_on_idle: bot.details.auto_compact_on_idle,
            keep_context: bot.details.context_enabled,
            quota_resume_enabled: bot.details.quota_resume_enabled.unwrap_or(true),
            quota_supported: true,
            picked_utility: None,
            picked_own: None,
            source_utility: bot.details.utility.clone(),
            source_own: bot.details.compactor_model.clone(),
            folder: None,
            chosen: None,
            source_permissions: bot.details.permissions.clone(),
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
            auto_compact_tokens: Some(self.auto_compact_tokens),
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

fn picker_value(s: &State) -> picker::Data<'_> {
    let Some(form) = &s.sidebar.bot_dialog else {
        return picker::Data::default();
    };
    let (models, value) = match form.picking {
        Picking::Model => (
            &s.choices,
            Some(form.model.as_str()).filter(|m| !m.is_empty()),
        ),
        Picking::Utility => (&form.offered, form.own_model()),
    };
    picker::Data {
        catalog: Catalog {
            models,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value,
    }
}

fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.sidebar.bot_picker,
        data: picker_value,
        change: |s, model, _| {
            let Some(form) = &mut s.sidebar.bot_dialog else {
                return;
            };
            match form.picking {
                Picking::Model => {
                    form.model = model;
                    s.read_permissions();
                }
                Picking::Utility => form.picked_own = Some(Some(model)),
            }
        },
        favorite: State::toggle_favorite,
    }
}

/// The model picker over the dialog, while it is open.
pub fn picker(
    s: &State,
    theme: &Theme,
    window_width: f32,
    window_height: f32,
    sheet: bool,
) -> Option<El> {
    let form = s.sidebar.bot_dialog.as_ref()?;
    s.sidebar.bot_picker.open.then(|| {
        picker::view(
            theme,
            &s.sidebar.bot_picker,
            picker_value(s),
            picker_host(),
            picker::Frame {
                anchor: match form.picking {
                    Picking::Model => MODEL_KEY,
                    Picking::Utility => UTILITY_MODEL_KEY,
                },
                width: window_width.min(view::WIDTH) - 2.0 * kit::space::XL,
                window_height,
                sheet,
            },
        )
    })
}

impl State {
    pub fn open_fork_dialog(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let project_label = self
            .sidebar
            .store
            .projects
            .iter()
            .find(|p| p.id == bot.details.project_id)
            .map(|p| p.name.clone());
        let mut form = BotDialog::from_bot(bot, project_label);
        form.quota_supported = self
            .bots
            .iter()
            .any(|b| b.details.quota_resume_enabled.is_some());
        let personal = form.personal;
        self.sidebar.bot_dialog = Some(form);
        self.sidebar.bot_picker = picker::PickerState::default();
        self.request(Want::Utility);
        self.ask(Request::Favorites);
        self.ask(Request::Engines);
        if personal {
            self.read_permissions();
        }
    }

    /// What the switches can enforce depends on the model, so they are read again for each.
    fn read_permissions(&mut self) {
        if let Some(form) = self.sidebar.bot_dialog.as_ref().filter(|f| f.personal) {
            let model = form.model.clone();
            self.ask(Request::Permissions { model });
        }
    }

    pub(in crate::ui) fn permissions_read(
        &mut self,
        model: &str,
        result: Result<Vec<PermissionInfo>, String>,
    ) {
        let Some(form) = self
            .sidebar
            .bot_dialog
            .as_mut()
            .filter(|f| f.model == model)
        else {
            return;
        };
        match result {
            Ok(items) => {
                form.permissions = items;
                form.permissions_error = None;
            }
            Err(error) => {
                form.permissions.clear();
                form.permissions_error = Some(if error.is_empty() {
                    "Could not load permissions".to_owned()
                } else {
                    error
                });
            }
        }
    }

    pub fn clear_fork_model(&mut self) {
        if let Some(form) = &mut self.sidebar.bot_dialog {
            form.model.clear();
            self.read_permissions();
        }
    }

    /// Opens the model picker for one of the dialog's two model fields.
    pub fn pick_fork_model(&mut self, target: Picking, tx: &mut Tx) {
        let section = {
            let saved = self.overview.store.utility().data;
            let Some(form) = &self.sidebar.bot_dialog else {
                return;
            };
            form.section(saved)
        };
        let Some(form) = &mut self.sidebar.bot_dialog else {
            return;
        };
        form.picking = target;
        if target == Picking::Utility {
            let own = form.own_model().map(str::to_owned);
            form.offered = self
                .choices
                .iter()
                .filter(|m| {
                    Some(&m.id) == own.as_ref()
                        || (is_native(&m.id) && (section != PRIVATE || !records_text(&m.id)))
                })
                .cloned()
                .collect();
        }
        let key = match target {
            Picking::Model => MODEL_KEY,
            Picking::Utility => UTILITY_MODEL_KEY,
        };
        picker::open(self, picker_host(), key, tx);
    }

    pub fn close_fork_dialog(&mut self) {
        if self.sidebar.bot_dialog.as_ref().is_some_and(|f| f.pending) {
            return;
        }
        self.sidebar.bot_dialog = None;
        self.sidebar.bot_picker = picker::PickerState::default();
    }

    pub fn submit_fork_dialog(&mut self) {
        let Some(form) = self.sidebar.bot_dialog.as_mut() else {
            return;
        };
        if !form.can_submit() {
            return;
        }
        form.pending = true;
        form.error = None;
        let bot_id = form.bot_id.clone();
        let request = Box::new(form.to_request());
        self.ask(Request::ForkBot { bot_id, request });
    }

    pub(in crate::ui) fn bot_forked(&mut self, bot_id: &str, result: Result<Bot, String>) {
        match result {
            Ok(created) => {
                self.sidebar.bot_dialog = None;
                let new_id = created.id.clone();
                self.bots.retain(|b| b.id != new_id);
                self.bots.push(created);
                self.sort_bots();
                self.select(&new_id);
                self.ask(Request::Bots);
                self.sidebar
                    .ask(sidebar_worker::Command::Fetch(sidebar_api::Want::Projects));
                self.sidebar
                    .ask(sidebar_worker::Command::Fetch(sidebar_api::Want::Sessions));
            }
            Err(err) => {
                if let Some(form) = self.sidebar.bot_dialog.as_mut()
                    && form.bot_id == bot_id
                {
                    form.pending = false;
                    form.error = Some(if err.is_empty() {
                        "Could not fork bot".to_owned()
                    } else {
                        err
                    });
                }
            }
        }
    }
}
