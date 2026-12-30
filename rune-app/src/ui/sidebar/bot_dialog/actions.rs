//! Opening, filling, sending and closing the dialog, and its model picker.

use std::sync::atomic::{AtomicU64, Ordering};

use rune::{El, Tx};

use super::super::super::kit::{self, Theme, picker};
use super::super::super::{Request, State};
use super::{BotDialog, MODEL_KEY, Mode, PRIVATE, Picking, UTILITY_MODEL_KEY};
use super::{is_native, records_text, view};
use crate::model::overview::api::Want;
use crate::model::picker::Catalog;
use crate::model::sidebar::api as sidebar_api;
use crate::model::sidebar::worker as sidebar_worker;
use crate::model::types::{Bot, PermissionInfo};

/// Never restarts, so a reply to an earlier dialog cannot match a later one.
static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);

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
    fn project_name(&self, project_id: &str) -> Option<String> {
        self.sidebar
            .store
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.name.clone())
    }

    pub fn open_new_bot_dialog(&mut self, project_id: &str) {
        let label = self.project_name(project_id);
        self.show_bot_dialog(BotDialog::new_project(project_id, label));
    }

    pub fn open_new_personal_bot_dialog(&mut self) {
        self.show_bot_dialog(BotDialog::new_personal());
    }

    pub fn open_fork_dialog(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let label = self.project_name(&bot.details.project_id);
        self.show_bot_dialog(BotDialog::from_bot(bot, label));
    }

    fn show_bot_dialog(&mut self, mut form: BotDialog) {
        // Unknown with no bots yet; an older daemon lists them without the field.
        form.quota_supported = self.bots.is_empty()
            || self
                .bots
                .iter()
                .any(|b| b.details.quota_resume_enabled.is_some());
        let personal = form.personal;
        self.sidebar.bots_empty_open = false;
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

    /// The daemon answers again: switches that could not be read are asked for once more.
    pub(in crate::ui) fn reread_bot_dialog(&mut self) {
        let failed = self
            .sidebar
            .bot_dialog
            .as_ref()
            .is_some_and(|f| f.permissions_error.is_some());
        if failed {
            self.request(Want::Utility);
            self.read_permissions();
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

    pub fn clear_dialog_model(&mut self) {
        if let Some(form) = &mut self.sidebar.bot_dialog {
            form.model.clear();
            self.read_permissions();
        }
    }

    /// Opens the model picker for one of the dialog's two model fields.
    pub fn pick_dialog_model(&mut self, target: Picking, tx: &mut Tx) {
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

    /// Cancel, Escape, the close button and the backdrop; none works while the request runs.
    pub fn close_bot_dialog(&mut self) {
        if self.sidebar.bot_dialog.as_ref().is_some_and(|f| f.pending) {
            return;
        }
        self.sidebar.bot_dialog = None;
        self.sidebar.bot_picker = picker::PickerState::default();
    }

    /// Sends the form once: `pending` holds off a second press until the reply.
    pub fn submit_bot_dialog(&mut self) {
        let Some(form) = self.sidebar.bot_dialog.as_mut() else {
            return;
        };
        if !form.can_submit() {
            return;
        }
        form.pending = true;
        form.error = None;
        form.ticket = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
        let ticket = form.ticket;
        let request = Box::new(form.to_request());
        let ask = match &form.mode {
            Mode::Fork { bot_id } => Request::ForkBot {
                bot_id: bot_id.clone(),
                request,
                ticket,
            },
            Mode::Project { project_id } => Request::CreateBot {
                project_id: Some(project_id.clone()),
                request,
                ticket,
            },
            Mode::Personal => Request::CreateBot {
                project_id: None,
                request,
                ticket,
            },
        };
        self.ask(ask);
    }

    /// The reply of a create or fork. Only the dialog still waiting for it takes it.
    pub(in crate::ui) fn bot_made(&mut self, ticket: u64, result: Result<Bot, String>) {
        let Some(form) = self
            .sidebar
            .bot_dialog
            .as_mut()
            .filter(|f| f.pending && f.ticket == ticket)
        else {
            return;
        };
        match result {
            Ok(created) => {
                self.sidebar.bot_dialog = None;
                let new_id = created.id.clone();
                // A live event may have listed it already.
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
                form.pending = false;
                let fallback = if form.forking() {
                    "Could not fork bot"
                } else {
                    "Could not create bot"
                };
                form.error = Some(if err.is_empty() {
                    fallback.to_owned()
                } else {
                    err
                });
                // It may have been made after all; the list will tell.
                self.ask(Request::Bots);
            }
        }
    }
}
