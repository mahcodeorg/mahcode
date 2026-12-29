//! Actions and generation-checked reply handling for the bot preferences dialog.

use std::sync::mpsc::Receiver;

use super::{GeneralFields, OpenSession};
use crate::model::settings::types::{
    Command, MailboxInput, Reply, SettingsPage, StampedCommand, StampedReply,
};
use crate::model::settings::worker;
use crate::model::source::Source;
use crate::ui::State;

/// Answers queued preferences commands synchronously on this thread (for tests/fixtures).
pub fn serve_pending(state: &mut State, rx: &Receiver<StampedCommand>, source: &Source) {
    while let Ok(stamped) = rx.try_recv() {
        let reply = worker::execute(source, stamped.command);
        state.apply_preferences(StampedReply {
            generation: stamped.generation,
            reply,
        });
    }
}

impl State {
    /// Public entry point to open a bot's preferences dialog on a specific page (used by the
    /// overview gear button and later by context menus).
    pub fn open_preferences(&mut self, bot_id: &str, page: SettingsPage) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
            return;
        };
        let opening = self.preferences.next_gen();
        let ses = OpenSession::new(opening, &bot, page);
        self.preferences.session = Some(ses);
        if !bot.personal() {
            self.preferences.send(Command::LoadMailbox {
                bot_id: bot.id.clone(),
            });
        }
        if bot.personal() {
            self.preferences.send(Command::LoadPermissions {
                model: bot.selected_model.clone(),
            });
            self.preferences.send(Command::LoadAccess {
                bot_id: bot.id.clone(),
            });
            self.preferences.send(Command::LoadTelegram);
        }
        self.preferences
            .send(Command::LoadSchedules { bot_id: bot.id });
    }

    pub fn select_preferences_page(&mut self, page: SettingsPage) {
        if let Some(ses) = self.preferences.session.as_mut() {
            ses.page = page;
            ses.phone_menu = false;
        }
    }

    pub fn close_preferences(&mut self) {
        if self.preferences.busy() {
            return;
        }
        // Dropping the session clears draft, mailbox, schedules, permissions, and zeroizes any
        // unsent Telegram token immediately.
        self.preferences.session = None;
    }

    pub fn save_preferences(&mut self) {
        let Some(ses) = self.preferences.session.as_mut() else {
            return;
        };
        ses.sync_draft_from_fields();
        if ses.busy() || ses.draft.validation_error().is_some() {
            return;
        }
        let bot_id = ses.bot_id.clone();
        let mailbox_cmd = if ses.mailbox.edited {
            let saved_branch = ses
                .mailbox
                .info
                .as_ref()
                .and_then(|i| i.mailbox.as_ref())
                .map(|m| m.branch.as_str())
                .unwrap_or("");
            let next_branch = ses.mailbox.branch.text.trim();
            let input = MailboxInput {
                enabled: ses.mailbox.enabled,
                file: ses.mailbox.file.text.trim().to_owned(),
                instructions: ses.mailbox.instructions.text.trim().to_owned(),
                branch: (next_branch != saved_branch).then(|| next_branch.to_owned()),
                take_over: ses.mailbox.take_over.then_some(true),
            };
            ses.mailbox.saving = true;
            ses.mailbox.error = None;
            ses.pending_mailbox = true;
            Some(Command::SaveMailbox {
                bot_id: bot_id.clone(),
                input,
            })
        } else {
            None
        };
        let patch = ses.draft.patch_json();
        let patch_cmd = if patch.as_object().is_some_and(|m| !m.is_empty()) {
            ses.saving = true;
            ses.error = None;
            ses.pending_patch = true;
            Some(Command::PatchBot { bot_id, patch })
        } else {
            None
        };
        if let Some(cmd) = mailbox_cmd {
            self.preferences.send(cmd);
        }
        if let Some(cmd) = patch_cmd {
            self.preferences.send(cmd);
        }
    }

    pub fn confirm_delete_bot(&mut self) {
        let Some(ses) = self.preferences.session.as_mut() else {
            return;
        };
        if ses.busy() {
            return;
        }
        ses.deleting = true;
        ses.delete_error = None;
        let bot_id = ses.bot_id.clone();
        let delete_folder = ses.delete_folder;
        self.preferences.send(Command::DeleteBot {
            bot_id,
            delete_folder,
        });
    }

    pub fn set_bot_private(&mut self, is_private: bool, confirm_name: Option<String>) {
        let Some(ses) = self.preferences.session.as_mut() else {
            return;
        };
        if ses.private_busy {
            return;
        }
        ses.private_busy = true;
        ses.private_error = None;
        let bot_id = ses.bot_id.clone();
        self.preferences.send(Command::SetPrivate {
            bot_id,
            is_private,
            confirm_name,
        });
    }

    pub fn apply_preferences(&mut self, stamped: StampedReply) {
        let generation = stamped.generation;
        match stamped.reply {
            // BotPatched and BotDeleted always update the bots list, even if the dialog moved on.
            Reply::BotPatched { bot_id, result } => {
                if let Ok(updated) = &result
                    && let Some(slot) = self.bots.iter_mut().find(|b| b.id == bot_id)
                {
                    *slot = updated.clone();
                }
                let Some(ses) = self.preferences.session.as_mut() else {
                    return;
                };
                if ses.generation != generation || ses.bot_id != bot_id {
                    return;
                }
                ses.saving = false;
                ses.pending_patch = false;
                match result {
                    Ok(updated) => {
                        ses.draft.reset_to_bot(&updated);
                        ses.fields = GeneralFields::from_draft(&ses.draft);
                        ses.error = None;
                        // Close only when nothing else asked for in this save is still pending or failed.
                        if !ses.pending_mailbox && !ses.mailbox.edited {
                            self.preferences.session = None;
                        }
                    }
                    Err(err) => {
                        ses.error = Some(err.message);
                    }
                }
            }
            Reply::BotDeleted { bot_id, result } => {
                if result.is_ok() {
                    self.bots.retain(|b| b.id != bot_id);
                    if self.selected.as_deref() == Some(&bot_id) {
                        self.selected = None;
                        self.managed = None;
                    }
                }
                let Some(ses) = self.preferences.session.as_mut() else {
                    return;
                };
                if ses.generation != generation || ses.bot_id != bot_id {
                    return;
                }
                ses.deleting = false;
                match result {
                    Ok(()) => {
                        self.preferences.session = None;
                    }
                    Err(err) => {
                        ses.delete_error = Some(err.message);
                    }
                }
            }
            // All other replies belong strictly to the dialog opening that issued them.
            other => {
                let Some(ses) = self.preferences.session.as_mut() else {
                    return;
                };
                if ses.generation != generation {
                    return;
                }
                match other {
                    Reply::PrivateSet { bot_id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.private_busy = false;
                        match result {
                            Ok(updated) => {
                                if let Some(slot) = self.bots.iter_mut().find(|b| b.id == bot_id) {
                                    *slot = updated;
                                }
                                ses.private_confirming = false;
                                ses.fields.private_typed.clear();
                                ses.private_error = None;
                            }
                            Err(err) => ses.private_error = Some(err.message),
                        }
                    }
                    Reply::Permissions(result) => {
                        ses.permissions.loading = false;
                        match result {
                            Ok(items) => {
                                ses.permissions.items = items;
                                ses.permissions.loaded = true;
                                ses.permissions.error = None;
                            }
                            Err(err) => ses.permissions.error = Some(err.message),
                        }
                    }
                    Reply::Access { bot_id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.permissions.access_busy = false;
                        match result {
                            Ok(access) => {
                                ses.permissions.access = Some(access);
                                ses.permissions.access_error = None;
                                ses.permissions.add_folder_open = false;
                                ses.permissions.add_folder_path.clear();
                            }
                            Err(err) => ses.permissions.access_error = Some(err.message),
                        }
                    }
                    Reply::MailboxLoaded { bot_id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.mailbox.loading = false;
                        match result {
                            Ok(info) => {
                                ses.mailbox.supported = true;
                                ses.mailbox.load_error = None;
                                let mb = info.mailbox.as_ref();
                                if !ses.mailbox.edited {
                                    ses.mailbox.enabled = mb.is_some_and(|m| m.enabled);
                                    let file = mb
                                        .map(|m| m.file.clone())
                                        .or_else(|| info.suggested_file.clone())
                                        .unwrap_or_default();
                                    ses.mailbox.file = rune::TextEdit::new(file);
                                    ses.mailbox.branch = rune::TextEdit::new(
                                        mb.map(|m| m.branch.clone()).unwrap_or_default(),
                                    );
                                    ses.mailbox.instructions = rune::TextEdit::new(
                                        mb.map(|m| m.instructions.clone()).unwrap_or_default(),
                                    );
                                }
                                ses.mailbox.info = Some(info);
                            }
                            Err(err) => {
                                if err.status == 404 || err.status == 405 {
                                    ses.mailbox.supported = false;
                                } else {
                                    ses.mailbox.supported = true;
                                    ses.mailbox.load_error = Some(err.message);
                                }
                            }
                        }
                    }
                    Reply::MailboxSaved { bot_id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.mailbox.saving = false;
                        ses.pending_mailbox = false;
                        match result {
                            Ok(info) => {
                                let has_last_error = info
                                    .mailbox
                                    .as_ref()
                                    .is_some_and(|m| m.last_error.is_some());
                                ses.mailbox.edited = false;
                                ses.mailbox.error = None;
                                ses.mailbox.taken_by = None;
                                ses.mailbox.take_over = false;
                                ses.mailbox.info = Some(info);
                                if has_last_error {
                                    ses.page = SettingsPage::Mailbox;
                                } else if !ses.pending_patch && !ses.draft.is_dirty() {
                                    self.preferences.session = None;
                                }
                            }
                            Err(err) => {
                                ses.page = SettingsPage::Mailbox;
                                if err.code.as_deref() == Some("mailbox_in_use") {
                                    ses.mailbox.taken_by = Some(err.message);
                                } else {
                                    ses.mailbox.error = Some(err.message);
                                }
                            }
                        }
                    }
                    Reply::MailboxChecked { bot_id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.mailbox.checking = false;
                        match result {
                            Ok((summary, info)) => {
                                if let Some(info) = info {
                                    ses.mailbox.info = Some(info);
                                }
                                ses.mailbox.check_result = Some(summary);
                                ses.mailbox.error = None;
                            }
                            Err(err) => ses.mailbox.error = Some(err.message),
                        }
                    }
                    Reply::SchedulesLoaded { bot_id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.schedules.loading = false;
                        match result {
                            Ok(items) => {
                                ses.schedules.items = items;
                                ses.schedules.loaded = true;
                                ses.schedules.error = None;
                            }
                            Err(err) => ses.schedules.error = Some(err.message),
                        }
                    }
                    Reply::ScheduleSaved {
                        bot_id,
                        is_edit,
                        result,
                    } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        if let Some(ed) = ses.schedules.editor.as_mut() {
                            ed.saving = false;
                        }
                        match result {
                            Ok(saved) => {
                                if is_edit {
                                    if let Some(slot) =
                                        ses.schedules.items.iter_mut().find(|a| a.id == saved.id)
                                    {
                                        *slot = saved;
                                    }
                                } else {
                                    ses.schedules.items.push(saved);
                                }
                                ses.schedules.editor = None;
                                ses.schedules.error = None;
                            }
                            Err(err) => {
                                if let Some(ed) = ses.schedules.editor.as_mut() {
                                    ed.error = Some(err.message);
                                }
                            }
                        }
                    }
                    Reply::ScheduleToggled { bot_id, result, .. } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.schedules.busy_id = None;
                        match result {
                            Ok(updated) => {
                                if let Some(slot) =
                                    ses.schedules.items.iter_mut().find(|a| a.id == updated.id)
                                {
                                    *slot = updated;
                                }
                                ses.schedules.error = None;
                            }
                            Err(err) => ses.schedules.error = Some(err.message),
                        }
                    }
                    Reply::ScheduleDeleted { bot_id, id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.schedules.busy_id = None;
                        ses.schedules.deleting_id = None;
                        match result {
                            Ok(()) => {
                                ses.schedules.items.retain(|a| a.id != id);
                                ses.schedules.error = None;
                            }
                            Err(err) => ses.schedules.error = Some(err.message),
                        }
                    }
                    Reply::ScheduleRan { bot_id, result, .. } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.schedules.busy_id = None;
                        match result {
                            Ok(()) => {
                                self.preferences.send(Command::LoadSchedules { bot_id });
                            }
                            Err(err) => ses.schedules.error = Some(err.message),
                        }
                    }
                    Reply::SchedulePreviewed { seq, result } => {
                        let Some(ed) = ses.schedules.editor.as_mut() else {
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
                        ses.telegram.loading = false;
                        ses.telegram.busy = false;
                        match result {
                            Ok(status) => {
                                ses.telegram.status = Some(status);
                                ses.telegram.error = None;
                                ses.telegram.connect_error = None;
                                ses.telegram.unpair_confirm = false;
                                if connect {
                                    ses.telegram.token.clear();
                                }
                            }
                            Err(err) => {
                                if connect {
                                    ses.telegram.connect_error = Some(err.message);
                                    ses.telegram.token.clear();
                                } else {
                                    ses.telegram.error = Some(err.message);
                                }
                            }
                        }
                    }
                    Reply::BotPatched { .. } | Reply::BotDeleted { .. } => unreachable!(),
                }
            }
        }
    }
}
