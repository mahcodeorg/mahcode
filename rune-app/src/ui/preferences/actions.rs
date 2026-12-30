//! Actions and generation-checked reply handling for the bot preferences dialog.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use super::OpenSession;
use crate::model::overview::api::Want;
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
        let mut ses = OpenSession::new(opening, &bot, page);
        ses.schedules.loading = true;
        ses.mailbox.loading = !bot.personal();
        ses.permissions.loading = bot.personal();
        ses.telegram.loading = bot.personal();
        self.preferences.session = Some(ses);
        // The overview asks for these only while it is open.
        self.request(Want::Models);
        self.request(Want::Utility);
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
            self.preferences.send(Command::LoadTelegram {
                after: Duration::ZERO,
                poll: 0,
            });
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
        // Everything typed goes with the session.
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
        let patch = ses.draft.patch_json();
        let patch = patch
            .as_object()
            .is_some_and(|m| !m.is_empty())
            .then_some(patch);
        // The mailbox is its own record and goes first: when it fails, the bot is not saved
        // either and the dialog stays to show why.
        if ses.mailbox.dirty() {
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
            ses.error = None;
            ses.queued_patch = patch;
            self.preferences
                .send(Command::SaveMailbox { bot_id, input });
        } else if let Some(patch) = patch {
            ses.saving = true;
            ses.error = None;
            self.preferences.send(Command::PatchBot { bot_id, patch });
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
                match result {
                    Ok(_) => self.preferences.session = None,
                    Err(err) => {
                        ses.error = Some(err.message);
                    }
                }
            }
            Reply::BotDeleted { bot_id, result } => {
                if result.is_ok() {
                    let gone = self
                        .bots
                        .iter()
                        .find(|b| b.id == bot_id)
                        .map(|b| b.session_id.clone());
                    if self.selected.as_deref() == Some(&bot_id) {
                        self.deselect();
                    }
                    if let Some(session_id) = gone {
                        self.drafts.remove(&session_id);
                    }
                    self.bots.retain(|b| b.id != bot_id);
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
            Reply::PrivateSet { bot_id, result } => {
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
                ses.private_busy = false;
                match result {
                    Ok(_) => {
                        ses.private_confirming = false;
                        ses.fields.private_typed.clear();
                        ses.private_error = None;
                    }
                    Err(err) => ses.private_error = Some(err.message),
                }
            }
            Reply::UiStateLoaded(result) => {
                self.app_settings.ui_state_loading = false;
                match result {
                    Ok(doc) => {
                        self.app_settings.ui_state_error = None;
                        self.app_settings.ui_state_saved_usage = Some(doc.prefs.usage.clone());
                        self.apply_ui_state_doc(doc, false);
                    }
                    Err(err) => {
                        self.app_settings.ui_state_error = Some(err.message.clone());
                        self.sidebar.store.ui_state_error = Some(err.message);
                    }
                }
            }
            Reply::UiStateSaved(result) => {
                self.app_settings.ui_state_saving = false;
                let from_sidebar = std::mem::take(&mut self.app_settings.sidebar_option_saving);
                match result {
                    Ok(doc) => {
                        self.app_settings.ui_state_error = None;
                        self.app_settings.ui_state_saved_usage = Some(doc.prefs.usage.clone());
                        self.apply_ui_state_doc(doc, false);
                    }
                    Err(err) => {
                        if let Some(confirmed) = self.app_settings.confirmed_sidebar_prefs.clone() {
                            self.sidebar.store.ui_state.prefs.sidebar = confirmed;
                        }
                        if let Some(saved) = self.app_settings.ui_state_saved_usage.clone() {
                            self.sidebar.store.ui_state.prefs.usage = saved;
                        }
                        self.app_settings.ui_state_error = Some(err.message.clone());
                        if from_sidebar {
                            self.show_toast(err.message, crate::ui::kit::ToastTone::Error);
                        }
                    }
                }
            }
            Reply::UsageOverviewLoaded { seq, result } => self.usage_overview_loaded(seq, result),
            Reply::UsageRefreshedAll { seq, result } => self.usage_refreshed_all(seq, result),
            Reply::UsageProviderRefreshed {
                provider,
                seq,
                result,
            } => self.usage_provider_refreshed(provider, seq, result),
            Reply::UsageHistoryLoaded {
                provider,
                window,
                days,
                result,
            } => self.usage_history_loaded(&provider, &window, days, result),
            Reply::RelayStatusLoaded(result) => self.relay_status_loaded(result),
            Reply::SessionProcessesLoaded { session_id, result } => {
                self.session_processes_loaded(session_id, result)
            }
            Reply::QuotaWarmupLoaded(result) => {
                self.app_settings.warmup_loading = false;
                match result {
                    Ok(settings) => {
                        self.app_settings.warmup_saved = settings.clone();
                        self.app_settings.warmup_draft = settings;
                        self.app_settings.warmup_loaded = true;
                        self.app_settings.warmup_error = None;
                    }
                    Err(err) => {
                        self.app_settings.warmup_error = Some(err.message);
                    }
                }
            }
            Reply::QuotaWarmupSaved(result) => {
                self.app_settings.warmup_saving = false;
                match result {
                    Ok(settings) => {
                        self.app_settings.warmup_saved = settings.clone();
                        self.app_settings.warmup_draft = settings;
                        self.app_settings.warmup_loaded = true;
                        self.app_settings.warmup_error = None;
                        self.show_toast(
                            "Quota warm-up settings saved",
                            crate::ui::kit::ToastTone::Info,
                        );
                    }
                    Err(err) => {
                        self.app_settings.warmup_error = Some(err.message);
                    }
                }
            }
            Reply::ModelsCatalogLoaded(result) => {
                self.app_settings.models_loading = false;
                match result {
                    Ok(items) => {
                        self.app_settings.models_catalog = items;
                        self.app_settings.models_catalog_rev =
                            self.app_settings.models_catalog_rev.wrapping_add(1);
                        self.app_settings.models_loaded = true;
                        self.app_settings.models_error = None;
                    }
                    Err(err) => {
                        self.app_settings.models_error = Some(err.message);
                    }
                }
            }
            Reply::SessionMcpLoaded { session_id, result } => {
                if self.app_settings.mcp_session_id.as_deref() != Some(session_id.as_str()) {
                    return;
                }
                self.app_settings.mcp_loading = false;
                match result {
                    Ok(servers) => {
                        self.app_settings.mcp_servers = servers;
                        self.app_settings.mcp_loaded = true;
                        self.app_settings.mcp_error = None;
                    }
                    Err(err) => {
                        self.app_settings.mcp_error = Some(err.message);
                    }
                }
            }
            Reply::TelegramSystemLoaded { seq, result } => {
                let tg = &mut self.app_settings.telegram;
                if seq != tg.system_seq || !self.app_settings.open {
                    return;
                }
                tg.system_loading = false;
                match result {
                    Ok(status) => {
                        tg.system_status = Some(status);
                        tg.system_failure = None;
                    }
                    Err(err) => {
                        tg.system_failure = Some(err.message);
                    }
                }
            }
            Reply::TelegramSystemActed {
                seq,
                is_test,
                result,
            } => {
                let tg = &mut self.app_settings.telegram;
                if seq != tg.system_seq {
                    return;
                }
                tg.system_busy = false;
                tg.system_seq = tg.system_seq.wrapping_add(1);
                match result {
                    Ok(status) => {
                        tg.system_status = Some(status);
                        tg.system_failure = None;
                        if is_test {
                            tg.system_notice = Some("Test message sent.".to_owned());
                        }
                    }
                    Err(err) => {
                        tg.system_failure = Some(err.message);
                        let next_seq = tg.system_seq;
                        self.preferences
                            .send_global(Command::LoadTelegramSystem { seq: next_seq });
                    }
                }
            }
            Reply::TelegramPersonalGlobalLoaded { seq, result } => {
                let tg = &mut self.app_settings.telegram;
                if seq != tg.personal_seq || !self.app_settings.open {
                    return;
                }
                tg.personal_loading = false;
                match result {
                    Ok(status) => {
                        tg.personal_status = Some(status);
                        tg.personal_failure = None;
                    }
                    Err(err) => {
                        tg.personal_failure = Some(err.message);
                    }
                }
            }
            Reply::TelegramPersonalGlobalActed { seq, result } => {
                let tg = &mut self.app_settings.telegram;
                if seq != tg.personal_seq {
                    return;
                }
                tg.personal_busy = false;
                tg.personal_seq = tg.personal_seq.wrapping_add(1);
                match result {
                    Ok(status) => {
                        tg.personal_status = Some(status);
                        tg.personal_failure = None;
                    }
                    Err(err) => {
                        tg.personal_failure = Some(err.message);
                        let next_seq = tg.personal_seq;
                        self.preferences
                            .send_global(Command::LoadTelegramPersonalGlobal { seq: next_seq });
                    }
                }
            }
            Reply::VoiceMessagesStateLoaded { seq, result } => {
                let tg = &mut self.app_settings.telegram;
                if seq != tg.voice_seq || !self.app_settings.open {
                    return;
                }
                if let Ok(state) = result {
                    tg.voice_state = state;
                }
            }
            Reply::SpeechStatusLoaded { seq, result } => {
                let sp = &mut self.app_settings.speech;
                if seq != sp.seq || !self.app_settings.open {
                    return;
                }
                sp.loading = false;
                match result {
                    Ok(status) => {
                        if !sp.server_fields_synced {
                            sp.server_url_input.text = status.server_url.clone();
                            sp.server_model_input.text = status.server_model.clone();
                            sp.server_fields_synced = true;
                        }
                        sp.status = Some(status);
                        sp.failure = None;
                    }
                    Err(err) => {
                        sp.failure = Some(err.message);
                    }
                }
            }
            Reply::SpeechActionFinished { seq, result } => {
                let sp = &mut self.app_settings.speech;
                if seq != sp.seq {
                    return;
                }
                sp.busy = false;
                sp.seq = sp.seq.wrapping_add(1);
                match result {
                    Ok(status) => {
                        sp.engine_draft = Some(status.engine.clone());
                        sp.server_url_input.text = status.server_url.clone();
                        sp.server_model_input.text = status.server_model.clone();
                        sp.server_fields_synced = true;
                        sp.status = Some(status);
                        sp.failure = None;
                    }
                    Err(err) => {
                        sp.failure = Some(err.message);
                    }
                }
            }
            Reply::SpeechTestFinished { seq, result } => {
                let sp = &mut self.app_settings.speech;
                if seq != sp.seq {
                    return;
                }
                sp.busy = false;
                sp.seq = sp.seq.wrapping_add(1);
                match result {
                    Ok(test) => {
                        sp.test = Some(test);
                        sp.failure = None;
                    }
                    Err(err) => {
                        sp.failure = Some(err.message);
                    }
                }
            }
            Reply::DevicesSettingsLoaded {
                seq,
                devices,
                relay,
            } => {
                let dev = &mut self.app_settings.devices;
                if seq != dev.seq || !self.app_settings.open {
                    return;
                }
                dev.loading = false;
                match devices {
                    Ok(list) => {
                        dev.devices = Some(list);
                        dev.error = None;
                    }
                    Err(err) => {
                        dev.error = Some(err.message);
                    }
                }
                if let Ok(status) = relay {
                    dev.relay = Some(status);
                }
            }
            Reply::RelayDeviceRevoked { seq, id, result } => {
                let dev = &mut self.app_settings.devices;
                if seq != dev.seq {
                    return;
                }
                dev.revoking = None;
                dev.seq = dev.seq.wrapping_add(1);
                match result {
                    Ok(()) => {
                        if let Some(list) = &mut dev.devices {
                            list.retain(|d| d.id != id);
                        }
                        dev.error = None;
                    }
                    Err(err) => {
                        dev.error = Some(err.message);
                    }
                }
            }
            other @ (Reply::AutomationsLoaded(_)
            | Reply::ProjectsLoaded(_)
            | Reply::AutomationSaved { .. }
            | Reply::AutomationToggled { .. }
            | Reply::AutomationDeleted { .. }
            | Reply::AutomationRan { .. }
            | Reply::AutomationRunsLoaded { .. }
            | Reply::AutomationSchedulePreviewed { .. }) => {
                crate::ui::automations::actions::apply_reply(self, other);
            }
            reply @ (Reply::MemoryReflectionLoaded { .. }
            | Reply::MemoryRunsLoaded(_)
            | Reply::MemorySettingsSaved(_)
            | Reply::MemoryReflectionTriggered(_)
            | Reply::MemoriesLoaded { .. }
            | Reply::MemoryCreated(_)
            | Reply::MemoryUpdated { .. }
            | Reply::MemoryDeleted { .. }) => {
                self.apply_memories_reply(reply);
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
                    Reply::Permissions(result) => {
                        ses.permissions.loading = false;
                        match result {
                            Ok(items) => {
                                ses.permissions.items = items;
                                ses.permissions.loaded = true;
                                ses.permissions.error = None;
                                // A bot without stored switches has the daemon's defaults.
                                ses.draft.adopt_default_permissions(&ses.permissions.items);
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
                                if !ses.mailbox.dirty() {
                                    ses.mailbox.reset_fields(&info);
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
                        let queued = ses.queued_patch.take();
                        match result {
                            Ok(info) => {
                                let has_last_error = info
                                    .mailbox
                                    .as_ref()
                                    .is_some_and(|m| m.last_error.is_some());
                                ses.mailbox.reset_fields(&info);
                                ses.mailbox.error = None;
                                ses.mailbox.taken_by = None;
                                ses.mailbox.take_over = false;
                                ses.mailbox.info = Some(info);
                                if has_last_error {
                                    ses.page = SettingsPage::Mailbox;
                                } else if let Some(patch) = queued {
                                    ses.saving = true;
                                    self.preferences.send(Command::PatchBot { bot_id, patch });
                                } else {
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
                        let saving = ses.schedules.editor.as_mut().filter(|ed| ed.saving);
                        match result {
                            Ok(saved) => {
                                if saving.is_some() {
                                    ses.schedules.editor = None;
                                }
                                if is_edit {
                                    if let Some(slot) =
                                        ses.schedules.items.iter_mut().find(|a| a.id == saved.id)
                                    {
                                        *slot = saved;
                                    }
                                } else {
                                    ses.schedules.items.push(saved);
                                }
                                ses.schedules.error = None;
                            }
                            Err(err) => {
                                if let Some(ed) = saving {
                                    ed.saving = false;
                                    ed.error = Some(err.message);
                                }
                            }
                        }
                    }
                    Reply::ScheduleToggled { bot_id, id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.schedules.busy.retain(|busy| *busy != id);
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
                        ses.schedules.busy.retain(|busy| *busy != id);
                        if ses.schedules.deleting_id.as_ref() == Some(&id) {
                            ses.schedules.deleting_id = None;
                        }
                        match result {
                            Ok(()) => {
                                ses.schedules.items.retain(|a| a.id != id);
                                ses.schedules.error = None;
                            }
                            Err(err) => ses.schedules.error = Some(err.message),
                        }
                    }
                    Reply::ScheduleRan { bot_id, id, result } => {
                        if ses.bot_id != bot_id {
                            return;
                        }
                        ses.schedules.busy.retain(|busy| *busy != id);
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
                                ed.preview_refused = false;
                            }
                            Err(err) => {
                                ed.preview = None;
                                ed.preview_refused = err.status == 400;
                                ed.preview_error = Some(err.message);
                            }
                        }
                    }
                    Reply::Telegram { result, poll } => {
                        let tg = &mut ses.telegram;
                        match poll {
                            Some(asked_at) => {
                                tg.loading = false;
                                match result {
                                    Ok(status) if asked_at == tg.actions => {
                                        tg.status = Some(status);
                                    }
                                    Err(err) if asked_at == tg.actions => {
                                        tg.error = Some(err.message);
                                    }
                                    _ => {}
                                }
                                // Quickly while something is about to change, as the web polls.
                                let waiting = tg.status.as_ref().is_none_or(|status| {
                                    status.state == "connecting"
                                        || status.bots.iter().any(|bot| bot.invite.is_some())
                                });
                                let poll = tg.actions;
                                self.preferences.send(Command::LoadTelegram {
                                    after: Duration::from_secs(if waiting { 2 } else { 10 }),
                                    poll,
                                });
                            }
                            None => {
                                tg.busy = false;
                                tg.actions += 1;
                                match result {
                                    Ok(status) => {
                                        tg.status = Some(status);
                                        tg.error = None;
                                        tg.unpair_confirm = false;
                                    }
                                    Err(err) => {
                                        tg.error = Some(err.message);
                                        tg.unpair_confirm = false;
                                    }
                                }
                            }
                        }
                    }
                    Reply::BotPatched { .. }
                    | Reply::BotDeleted { .. }
                    | Reply::PrivateSet { .. }
                    | Reply::UiStateLoaded(_)
                    | Reply::UiStateSaved(_)
                    | Reply::UsageOverviewLoaded { .. }
                    | Reply::UsageRefreshedAll { .. }
                    | Reply::UsageProviderRefreshed { .. }
                    | Reply::UsageHistoryLoaded { .. }
                    | Reply::RelayStatusLoaded(_)
                    | Reply::SessionProcessesLoaded { .. }
                    | Reply::QuotaWarmupLoaded(_)
                    | Reply::QuotaWarmupSaved(_)
                    | Reply::ModelsCatalogLoaded(_)
                    | Reply::SessionMcpLoaded { .. }
                    | Reply::AutomationsLoaded(_)
                    | Reply::ProjectsLoaded(_)
                    | Reply::AutomationSaved { .. }
                    | Reply::AutomationToggled { .. }
                    | Reply::AutomationDeleted { .. }
                    | Reply::AutomationRan { .. }
                    | Reply::AutomationRunsLoaded { .. }
                    | Reply::AutomationSchedulePreviewed { .. }
                    | Reply::MemoryReflectionLoaded { .. }
                    | Reply::MemoryRunsLoaded(_)
                    | Reply::MemorySettingsSaved(_)
                    | Reply::MemoryReflectionTriggered(_)
                    | Reply::MemoriesLoaded { .. }
                    | Reply::MemoryCreated(_)
                    | Reply::MemoryUpdated { .. }
                    | Reply::MemoryDeleted { .. }
                    | Reply::TelegramSystemLoaded { .. }
                    | Reply::TelegramSystemActed { .. }
                    | Reply::TelegramPersonalGlobalLoaded { .. }
                    | Reply::TelegramPersonalGlobalActed { .. }
                    | Reply::VoiceMessagesStateLoaded { .. }
                    | Reply::SpeechStatusLoaded { .. }
                    | Reply::SpeechActionFinished { .. }
                    | Reply::SpeechTestFinished { .. }
                    | Reply::DevicesSettingsLoaded { .. }
                    | Reply::RelayDeviceRevoked { .. } => unreachable!(),
                }
            }
        }
    }
}
