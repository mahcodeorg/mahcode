//! Actions and reply handling for the bot preferences dialog.

use std::sync::mpsc::Receiver;

use super::GeneralFields;
use crate::model::settings::draft::BotDraft;
use crate::model::settings::types::{Command, Reply, SettingsPage};
use crate::model::settings::worker;
use crate::model::source::Source;
use crate::ui::State;

/// Answers queued preferences commands synchronously on this thread (for tests/fixtures).
pub fn serve_pending(state: &mut State, rx: &Receiver<Command>, source: &Source) {
    while let Ok(cmd) = rx.try_recv() {
        let reply = worker::execute(source, cmd);
        state.apply_preferences(reply);
    }
}

impl State {
    /// Public entry point to open a bot's preferences dialog on a specific page (used by the
    /// overview gear button and later by context menus).
    pub fn open_preferences(&mut self, bot_id: &str, page: SettingsPage) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };
        let draft = BotDraft::from_bot(&bot);
        let fields = GeneralFields::from_draft(&draft);
        let p = &mut self.preferences;
        p.open = true;
        p.page = page;
        p.phone_menu = false;
        p.bot_id = Some(bot.id.clone());
        p.draft = Some(draft);
        p.fields = fields;
        p.saving = false;
        p.error = None;
        p.confirm_delete = false;
        p.delete_folder = false;
        p.deleting = false;
        p.delete_error = None;
        p.private_confirming = false;
        p.private_busy = false;
        p.private_error = None;
        p.utility_picker.open = false;
        if !bot.personal() {
            p.send(Command::LoadMailbox {
                bot_id: bot.id.clone(),
            });
        }
        if bot.personal() {
            p.send(Command::LoadPermissions {
                model: bot.selected_model.clone(),
            });
            p.send(Command::LoadAccess {
                bot_id: bot.id.clone(),
            });
            p.send(Command::LoadTelegram);
        }
        p.send(Command::LoadSchedules { bot_id: bot.id });
    }

    pub fn select_preferences_page(&mut self, page: SettingsPage) {
        self.preferences.page = page;
        self.preferences.phone_menu = false;
    }

    pub fn close_preferences(&mut self) {
        if self.preferences.busy() {
            return;
        }
        // Wipe any unsent Telegram token from memory immediately on close.
        self.preferences.telegram.token.clear();
        self.preferences.open = false;
        self.preferences.utility_picker.open = false;
        self.preferences.schedules.editor = None;
    }

    pub fn save_preferences(&mut self) {
        self.preferences.sync_draft_from_fields();
        let Some(draft) = self.preferences.draft.as_ref() else {
            return;
        };
        if self.preferences.busy() || draft.validation_error().is_some() {
            return;
        }
        if self.preferences.mailbox.edited {
            let mb = &mut self.preferences.mailbox;
            let saved_branch = mb
                .info
                .as_ref()
                .and_then(|i| i.mailbox.as_ref())
                .map(|m| m.branch.as_str())
                .unwrap_or("");
            let next_branch = mb.branch.text.trim();
            let input = crate::model::settings::types::MailboxInput {
                enabled: mb.enabled,
                file: mb.file.text.trim().to_owned(),
                instructions: mb.instructions.text.trim().to_owned(),
                branch: (next_branch != saved_branch).then(|| next_branch.to_owned()),
                take_over: mb.take_over.then_some(true),
            };
            mb.saving = true;
            mb.error = None;
            let bot_id = draft.bot_id.clone();
            self.preferences
                .send(Command::SaveMailbox { bot_id, input });
        }
        let patch = draft.patch_json();
        let is_dirty = patch.as_object().is_some_and(|m| !m.is_empty());
        if !is_dirty {
            return;
        }
        self.preferences.saving = true;
        self.preferences.error = None;
        self.preferences.send(Command::PatchBot {
            bot_id: draft.bot_id.clone(),
            patch,
        });
    }

    pub fn confirm_delete_bot(&mut self) {
        if self.preferences.busy() {
            return;
        }
        let Some(bot_id) = self.preferences.bot_id.clone() else {
            return;
        };
        self.preferences.deleting = true;
        self.preferences.delete_error = None;
        self.preferences.send(Command::DeleteBot {
            bot_id,
            delete_folder: self.preferences.delete_folder,
        });
    }

    pub fn set_bot_private(&mut self, is_private: bool, confirm_name: Option<String>) {
        if self.preferences.private_busy {
            return;
        }
        let Some(bot_id) = self.preferences.bot_id.clone() else {
            return;
        };
        self.preferences.private_busy = true;
        self.preferences.private_error = None;
        self.preferences.send(Command::SetPrivate {
            bot_id,
            is_private,
            confirm_name,
        });
    }

    pub fn apply_preferences(&mut self, reply: Reply) {
        match reply {
            Reply::BotPatched { bot_id, result } => {
                self.preferences.saving = false;
                match result {
                    Ok(updated) => {
                        if let Some(slot) = self.bots.iter_mut().find(|b| b.id == bot_id) {
                            *slot = updated.clone();
                        }
                        if let Some(draft) = self.preferences.draft.as_mut()
                            && draft.bot_id == bot_id
                        {
                            draft.reset_to_bot(&updated);
                            self.preferences.fields = GeneralFields::from_draft(draft);
                        }
                        self.preferences.error = None;
                        self.preferences.open = false;
                    }
                    Err(err) => {
                        // Keep the draft so the user never loses edits.
                        self.preferences.error = Some(err.message);
                    }
                }
            }
            Reply::BotDeleted { bot_id, result } => {
                self.preferences.deleting = false;
                match result {
                    Ok(()) => {
                        self.bots.retain(|b| b.id != bot_id);
                        if self.selected.as_deref() == Some(&bot_id) {
                            self.selected = None;
                            self.managed = None;
                        }
                        self.preferences.open = false;
                        self.preferences.confirm_delete = false;
                        self.preferences.delete_error = None;
                    }
                    Err(err) => {
                        self.preferences.delete_error = Some(err.message);
                    }
                }
            }
            Reply::PrivateSet { bot_id, result } => {
                self.preferences.private_busy = false;
                match result {
                    Ok(updated) => {
                        if let Some(slot) = self.bots.iter_mut().find(|b| b.id == bot_id) {
                            *slot = updated;
                        }
                        self.preferences.private_confirming = false;
                        self.preferences.fields.private_typed.clear();
                        self.preferences.private_error = None;
                    }
                    Err(err) => {
                        self.preferences.private_error = Some(err.message);
                    }
                }
            }
            Reply::Permissions(result) => {
                self.preferences.permissions.loading = false;
                match result {
                    Ok(items) => {
                        self.preferences.permissions.items = items;
                        self.preferences.permissions.loaded = true;
                        self.preferences.permissions.error = None;
                    }
                    Err(err) => self.preferences.permissions.error = Some(err.message),
                }
            }
            Reply::Access { result, .. } => {
                self.preferences.permissions.access_busy = false;
                match result {
                    Ok(access) => {
                        self.preferences.permissions.access = Some(access);
                        self.preferences.permissions.access_error = None;
                        self.preferences.permissions.add_folder_open = false;
                        self.preferences.permissions.add_folder_path.clear();
                    }
                    Err(err) => self.preferences.permissions.access_error = Some(err.message),
                }
            }
            Reply::MailboxLoaded { result, .. } => {
                self.preferences.mailbox.loading = false;
                match result {
                    Ok(info) => {
                        self.preferences.mailbox.supported = true;
                        self.preferences.mailbox.load_error = None;
                        let mb = info.mailbox.as_ref();
                        if !self.preferences.mailbox.edited {
                            self.preferences.mailbox.enabled = mb.is_some_and(|m| m.enabled);
                            let file = mb
                                .map(|m| m.file.clone())
                                .or_else(|| info.suggested_file.clone())
                                .unwrap_or_default();
                            self.preferences.mailbox.file = rune::TextEdit::new(file);
                            self.preferences.mailbox.branch = rune::TextEdit::new(
                                mb.map(|m| m.branch.clone()).unwrap_or_default(),
                            );
                            self.preferences.mailbox.instructions = rune::TextEdit::new(
                                mb.map(|m| m.instructions.clone()).unwrap_or_default(),
                            );
                        }
                        self.preferences.mailbox.info = Some(info);
                    }
                    Err(err) => {
                        if err.status == 404 || err.status == 405 {
                            self.preferences.mailbox.supported = false;
                        } else {
                            self.preferences.mailbox.supported = true;
                            self.preferences.mailbox.load_error = Some(err.message);
                        }
                    }
                }
            }
            Reply::MailboxSaved { result, .. } => {
                self.preferences.mailbox.saving = false;
                match result {
                    Ok(info) => {
                        self.preferences.mailbox.edited = false;
                        self.preferences.mailbox.error = None;
                        self.preferences.mailbox.taken_by = None;
                        self.preferences.mailbox.take_over = false;
                        self.preferences.mailbox.info = Some(info);
                    }
                    Err(err) => {
                        if err.code.as_deref() == Some("mailbox_in_use") {
                            self.preferences.mailbox.taken_by = Some(err.message);
                        } else {
                            self.preferences.mailbox.error = Some(err.message);
                        }
                    }
                }
            }
            Reply::MailboxChecked { result, .. } => {
                self.preferences.mailbox.checking = false;
                match result {
                    Ok((summary, info)) => {
                        if let Some(info) = info {
                            self.preferences.mailbox.info = Some(info);
                        }
                        self.preferences.mailbox.check_result = Some(summary);
                        self.preferences.mailbox.error = None;
                    }
                    Err(err) => self.preferences.mailbox.error = Some(err.message),
                }
            }
            Reply::SchedulesLoaded { result, .. } => {
                self.preferences.schedules.loading = false;
                match result {
                    Ok(items) => {
                        self.preferences.schedules.items = items;
                        self.preferences.schedules.loaded = true;
                        self.preferences.schedules.error = None;
                    }
                    Err(err) => self.preferences.schedules.error = Some(err.message),
                }
            }
            Reply::ScheduleSaved {
                is_edit, result, ..
            } => {
                if let Some(ed) = self.preferences.schedules.editor.as_mut() {
                    ed.saving = false;
                }
                match result {
                    Ok(saved) => {
                        if is_edit {
                            if let Some(slot) = self
                                .preferences
                                .schedules
                                .items
                                .iter_mut()
                                .find(|a| a.id == saved.id)
                            {
                                *slot = saved;
                            }
                        } else {
                            self.preferences.schedules.items.push(saved);
                        }
                        self.preferences.schedules.editor = None;
                        self.preferences.schedules.error = None;
                    }
                    Err(err) => {
                        if let Some(ed) = self.preferences.schedules.editor.as_mut() {
                            ed.error = Some(err.message);
                        }
                    }
                }
            }
            Reply::ScheduleToggled { result, .. } => {
                self.preferences.schedules.busy_id = None;
                match result {
                    Ok(updated) => {
                        if let Some(slot) = self
                            .preferences
                            .schedules
                            .items
                            .iter_mut()
                            .find(|a| a.id == updated.id)
                        {
                            *slot = updated;
                        }
                        self.preferences.schedules.error = None;
                    }
                    Err(err) => self.preferences.schedules.error = Some(err.message),
                }
            }
            Reply::ScheduleDeleted { id, result, .. } => {
                self.preferences.schedules.busy_id = None;
                self.preferences.schedules.deleting_id = None;
                match result {
                    Ok(()) => {
                        self.preferences.schedules.items.retain(|a| a.id != id);
                        self.preferences.schedules.error = None;
                    }
                    Err(err) => self.preferences.schedules.error = Some(err.message),
                }
            }
            Reply::ScheduleRan { bot_id, result, .. } => {
                self.preferences.schedules.busy_id = None;
                match result {
                    Ok(()) => {
                        self.preferences.send(Command::LoadSchedules { bot_id });
                    }
                    Err(err) => self.preferences.schedules.error = Some(err.message),
                }
            }
            Reply::SchedulePreviewed { seq, result } => {
                let Some(ed) = self.preferences.schedules.editor.as_mut() else {
                    return;
                };
                if ed.preview_seq != seq {
                    return;
                }
                ed.preview_loading = false;
                match result {
                    Ok(preview) => {
                        ed.preview = Some(preview);
                        ed.preview_error = None;
                    }
                    Err(err) => {
                        ed.preview = None;
                        ed.preview_error = Some(err.message);
                    }
                }
            }
            Reply::Telegram { result, connect } => {
                self.preferences.telegram.loading = false;
                self.preferences.telegram.busy = false;
                match result {
                    Ok(status) => {
                        self.preferences.telegram.status = Some(status);
                        self.preferences.telegram.error = None;
                        self.preferences.telegram.connect_error = None;
                        self.preferences.telegram.unpair_confirm = false;
                        // Token is cleared immediately upon successful connect.
                        if connect {
                            self.preferences.telegram.token.clear();
                        }
                    }
                    Err(err) => {
                        if connect {
                            self.preferences.telegram.connect_error = Some(err.message);
                            self.preferences.telegram.token.clear();
                        } else {
                            self.preferences.telegram.error = Some(err.message);
                        }
                    }
                }
            }
        }
    }
}
