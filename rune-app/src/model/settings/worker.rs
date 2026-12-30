//! Background thread running bot settings requests off the UI thread.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use super::types::{AutomationPatch, Command, Reply, StampedCommand, StampedReply};
use super::{api, memory, memory_api};
use crate::model::source::Source;

pub fn execute(source: &Source, cmd: Command) -> Reply {
    match cmd {
        Command::PatchBot { bot_id, patch } => Reply::BotPatched {
            result: api::patch_bot(source, &bot_id, &patch),
            bot_id,
        },
        Command::DeleteBot {
            bot_id,
            delete_folder,
        } => Reply::BotDeleted {
            result: api::delete_bot(source, &bot_id, delete_folder),
            bot_id,
        },
        Command::SetPrivate {
            bot_id,
            is_private,
            confirm_name,
        } => Reply::PrivateSet {
            result: api::set_bot_private(source, &bot_id, is_private, confirm_name.as_deref()),
            bot_id,
        },
        Command::LoadPermissions { model } => {
            Reply::Permissions(api::list_permissions(source, model.as_deref()))
        }
        Command::LoadAccess { bot_id } => Reply::Access {
            result: api::get_access(source, &bot_id),
            bot_id,
        },
        Command::AddFolder {
            bot_id,
            path,
            write,
        } => Reply::Access {
            result: api::add_folder(source, &bot_id, &path, write),
            bot_id,
        },
        Command::RemoveFolder { bot_id, folder_id } => Reply::Access {
            result: api::remove_folder(source, &bot_id, &folder_id),
            bot_id,
        },
        Command::SetAccessSendTo { bot_id, via_bot_id } => Reply::Access {
            result: api::set_access_send_to(source, &bot_id, via_bot_id.as_deref()),
            bot_id,
        },
        Command::AnswerAccessRequest {
            bot_id,
            request_id,
            answer,
        } => Reply::Access {
            result: api::answer_access_request(source, &bot_id, &request_id, answer),
            bot_id,
        },
        Command::LoadMailbox { bot_id } => Reply::MailboxLoaded {
            result: api::get_mailbox(source, &bot_id),
            bot_id,
        },
        Command::SaveMailbox { bot_id, input } => Reply::MailboxSaved {
            result: api::save_mailbox(source, &bot_id, &input),
            bot_id,
        },
        Command::CheckMailbox { bot_id } => Reply::MailboxChecked {
            result: api::check_mailbox(source, &bot_id),
            bot_id,
        },
        Command::LoadSchedules { bot_id } => Reply::SchedulesLoaded {
            result: api::list_schedules(source, &bot_id),
            bot_id,
        },
        Command::CreateSchedule { bot_id, input } => Reply::ScheduleSaved {
            result: api::create_schedule(source, &input),
            bot_id,
            is_edit: false,
        },
        Command::UpdateSchedule { bot_id, id, patch } => {
            let is_toggle = patch.name.is_none()
                && patch.prompt.is_none()
                && patch.schedule.is_none()
                && patch.enabled.is_some();
            let result = api::update_schedule(source, &id, &patch);
            if is_toggle {
                Reply::ScheduleToggled { bot_id, id, result }
            } else {
                Reply::ScheduleSaved {
                    bot_id,
                    is_edit: true,
                    result,
                }
            }
        }
        Command::DeleteSchedule { bot_id, id } => Reply::ScheduleDeleted {
            result: api::delete_schedule(source, &id),
            bot_id,
            id,
        },
        Command::RunSchedule { bot_id, id } => Reply::ScheduleRan {
            result: api::run_schedule(source, &id),
            bot_id,
            id,
        },
        Command::PreviewSchedule { seq, schedule } => Reply::SchedulePreviewed {
            seq,
            result: api::preview_schedule(source, &schedule),
        },
        Command::LoadTelegram { after, poll } => {
            std::thread::sleep(after);
            Reply::Telegram {
                result: api::telegram_status(source),
                poll: Some(poll),
            }
        }
        Command::InviteTelegram { bot_id } => Reply::Telegram {
            result: api::telegram_invite(source, &bot_id),
            poll: None,
        },
        Command::CancelInviteTelegram { bot_id } => Reply::Telegram {
            result: api::telegram_cancel_invite(source, &bot_id),
            poll: None,
        },
        Command::UnpairTelegram { bot_id } => Reply::Telegram {
            result: api::telegram_unpair(source, &bot_id),
            poll: None,
        },
        Command::LoadUiState => Reply::UiStateLoaded(api::load_ui_state(source)),
        Command::PutUiState {
            base_revision,
            patch,
            origin,
        } => Reply::UiStateSaved {
            origin,
            result: api::put_ui_state(source, base_revision, &patch),
        },
        Command::LoadUsageOverview { seq } => Reply::UsageOverviewLoaded {
            seq,
            result: api::load_usage_overview(source),
        },
        Command::RefreshUsageAll { seq } => Reply::UsageRefreshedAll {
            seq,
            result: api::refresh_usage_all(source),
        },
        Command::RefreshUsageProvider { provider, seq } => Reply::UsageProviderRefreshed {
            result: api::refresh_usage_provider(source, &provider),
            provider,
            seq,
        },
        Command::LoadUsageHistory {
            provider,
            window,
            days,
            since,
        } => Reply::UsageHistoryLoaded {
            result: api::load_usage_history(source, &provider, &window, since.as_deref()),
            provider,
            window,
            days,
        },
        Command::LoadRelayStatus => Reply::RelayStatusLoaded(api::load_relay_status(source)),
        Command::LoadSessionProcesses { session_id } => Reply::SessionProcessesLoaded {
            result: source.processes(&session_id).map(|list| {
                list.into_iter()
                    .filter(|p| p.status == "running")
                    .map(|p| p.id)
                    .collect()
            }),
            session_id,
        },
        Command::LoadQuotaWarmup => Reply::QuotaWarmupLoaded(api::load_quota_warmup(source)),
        Command::SaveQuotaWarmup(settings) => {
            Reply::QuotaWarmupSaved(api::save_quota_warmup(source, &settings))
        }
        Command::LoadModelsCatalog => Reply::ModelsCatalogLoaded(api::load_models_catalog(source)),
        Command::LoadSessionMcp {
            session_id,
            refresh,
        } => Reply::SessionMcpLoaded {
            result: api::list_session_mcp(source, &session_id, refresh),
            session_id,
        },
        Command::LoadAutomations => Reply::AutomationsLoaded(api::list_all_automations(source)),
        Command::LoadProjects => Reply::ProjectsLoaded(api::list_projects(source)),
        Command::CreateAutomation { input } => Reply::AutomationSaved {
            is_edit: false,
            result: api::create_full_automation(source, &input),
        },
        Command::UpdateAutomation { id, input } => Reply::AutomationSaved {
            is_edit: true,
            result: api::update_full_automation(source, &id, &input),
        },
        Command::ToggleAutomation { id, enabled } => {
            let patch = AutomationPatch {
                enabled: Some(enabled),
                ..Default::default()
            };
            Reply::AutomationToggled {
                result: api::update_schedule(source, &id, &patch),
                id,
            }
        }
        Command::DeleteAutomation { id } => Reply::AutomationDeleted {
            result: api::delete_schedule(source, &id),
            id,
        },
        Command::RunAutomation { id } => Reply::AutomationRan {
            result: api::run_automation(source, &id),
            id,
        },
        Command::LoadAutomationRuns { id, limit } => Reply::AutomationRunsLoaded {
            result: api::list_automation_runs(source, &id, limit),
            id,
        },
        Command::PreviewAutomationSchedule { seq, schedule } => {
            Reply::AutomationSchedulePreviewed {
                seq,
                result: api::preview_schedule(source, &schedule),
            }
        }
        Command::LoadMemoryReflection => Reply::MemoryReflectionLoaded {
            settings: memory_api::get_memory_settings(source),
            runs: memory_api::list_memory_runs(source, memory::RUNS_FETCH_LIMIT),
        },
        Command::LoadMemoryRuns { limit } => {
            Reply::MemoryRunsLoaded(memory_api::list_memory_runs(source, limit))
        }
        Command::SaveMemorySettings(settings) => {
            Reply::MemorySettingsSaved(memory_api::update_memory_settings(source, &settings))
        }
        Command::TriggerMemoryReflection => {
            Reply::MemoryReflectionTriggered(memory_api::trigger_memory_reflection(source))
        }
        Command::LoadMemories { seq, query } => Reply::MemoriesLoaded {
            seq,
            result: memory_api::list_memories(source, &query),
        },
        Command::CreateMemory { input } => {
            Reply::MemoryCreated(memory_api::create_memory(source, &input))
        }
        Command::UpdateMemory { id, patch } => Reply::MemoryUpdated {
            result: memory_api::update_memory(source, &id, &patch),
            id,
        },
        Command::DeleteMemory { id } => Reply::MemoryDeleted {
            result: memory_api::delete_memory(source, &id),
            id,
        },
        Command::LoadTelegramSystem { seq } => Reply::TelegramSystemLoaded {
            seq,
            result: super::telegram::system_status(source),
        },
        Command::RunTelegramSystem { seq, action } => {
            let is_test = matches!(action, super::telegram::TelegramSystemAction::Test);
            let is_connect = matches!(action, super::telegram::TelegramSystemAction::Connect(_));
            Reply::TelegramSystemActed {
                seq,
                is_test,
                is_connect,
                result: super::telegram::system_action(source, action),
            }
        }
        Command::LoadTelegramPersonalGlobal { seq } => Reply::TelegramPersonalGlobalLoaded {
            seq,
            result: super::telegram::personal_status_checked(source),
        },
        Command::RunTelegramPersonalGlobal { seq, action } => {
            let is_connect = matches!(action, super::telegram::TelegramPersonalAction::Connect(_));
            Reply::TelegramPersonalGlobalActed {
                seq,
                is_connect,
                result: super::telegram::personal_action(source, action),
            }
        }
        Command::LoadVoiceMessagesState { seq } => Reply::VoiceMessagesStateLoaded {
            seq,
            result: super::telegram::voice_state(source),
        },
        Command::LoadSpeechStatus { seq } => Reply::SpeechStatusLoaded {
            seq,
            result: super::speech::load_status(source),
        },
        Command::RunSpeechAction { seq, action } => Reply::SpeechActionFinished {
            seq,
            result: super::speech::run_action(source, action),
        },
        Command::RunSpeechTest { seq } => Reply::SpeechTestFinished {
            seq,
            result: super::speech::run_test(source),
        },
        Command::LoadDevicesSettings { seq } => Reply::DevicesSettingsLoaded {
            seq,
            devices: super::devices::list_devices(source),
            relay: api::load_relay_status(source),
        },
        Command::RevokeRelayDevice { seq, id } => Reply::RelayDeviceRevoked {
            seq,
            result: super::devices::revoke_device(source, &id),
            id,
        },
    }
}

/// Runs each command on a thread of its own: a mailbox check or a private-chat switch can take
/// minutes and must not hold up another page, or the next bot's dialog. The dialog itself orders
/// what has to be ordered.
pub fn run(
    source: Source,
    commands: Receiver<StampedCommand>,
    deliver: impl Fn(StampedReply) + Send + Sync + 'static,
) {
    let deliver = Arc::new(deliver);
    while let Ok(stamped) = commands.recv() {
        let (source, deliver) = (source.clone(), Arc::clone(&deliver));
        std::thread::spawn(move || {
            deliver(StampedReply {
                generation: stamped.generation,
                reply: execute(&source, stamped.command),
            });
        });
    }
}
