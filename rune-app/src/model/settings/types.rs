//! Wire types and worker messages for bot preferences.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::model::overview::types::{Automation, MailboxInfo, McpServer, ProjectRecord, Run};
use crate::model::sidebar::types::UiState;
use crate::model::types::Bot;

pub(super) fn nullable<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

/// A page inside the bot preferences dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    General,
    Avatar,
    Utility,
    Schedules,
    Permissions,
    Mailbox,
    Telegram,
}

impl SettingsPage {
    pub fn label(self) -> &'static str {
        match self {
            SettingsPage::General => "General",
            SettingsPage::Avatar => "Avatar",
            SettingsPage::Utility => "Utility model",
            SettingsPage::Schedules => "Schedules",
            SettingsPage::Permissions => "Permissions",
            SettingsPage::Mailbox => "Agent mailbox",
            SettingsPage::Telegram => "Telegram",
        }
    }
}

/// An error returned by a settings request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// HTTP status code, or 0 when the daemon was not reached.
    pub status: u16,
    /// Optional structured error code (e.g. `mailbox_in_use`).
    pub code: Option<String>,
    pub message: String,
}

impl Refusal {
    pub fn unreached(message: String) -> Refusal {
        Refusal {
            status: 0,
            code: None,
            message,
        }
    }
}

/// One switch described by `GET /api/bot-permissions`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PermissionInfo {
    pub key: String,
    #[serde(deserialize_with = "nullable")]
    pub label: String,
    #[serde(deserialize_with = "nullable")]
    pub help: String,
    #[serde(deserialize_with = "nullable")]
    pub default: bool,
    pub requires: Option<String>,
    pub note: Option<String>,
    pub locked_note: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub needs_unlock: bool,
}

/// Body for `PUT /api/bots/{id}/mailbox`.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct MailboxInput {
    pub enabled: bool,
    pub file: String,
    pub instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_over: Option<bool>,
}

/// Result of `POST /api/automations/preview`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SchedulePreview {
    #[serde(deserialize_with = "nullable")]
    pub valid: bool,
    pub error: Option<String>,
    pub description: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub next_runs: Vec<String>,
}

/// Body for `POST /api/automations` from the bot Schedules page.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AutomationInput {
    pub name: String,
    pub project_id: String,
    pub prompt: String,
    pub schedule: Value,
    pub enabled: bool,
    pub target_bot_id: String,
}

/// Body for `POST /api/automations` and `PATCH /api/automations/{id}` from the Automations page.
/// `model`, `agent` and `session_ttl_seconds` serialize even when `None` so PATCH clears them.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FullAutomationInput {
    pub name: String,
    pub project_id: String,
    pub prompt: String,
    pub schedule: Value,
    pub enabled: bool,
    pub model: Option<String>,
    pub agent: Option<String>,
    pub session_ttl_seconds: Option<u64>,
    pub overlap: String,
    pub catch_up: String,
}

/// Body for `PATCH /api/automations/{id}`.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct AutomationPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// A folder shared with a personal bot (`GET /api/bots/{id}/access`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SharedFolder {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub path: String,
    #[serde(deserialize_with = "nullable")]
    pub write: bool,
    #[serde(deserialize_with = "nullable")]
    pub available: bool,
}

/// A bot the owner can route access requests through.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SendOption {
    pub bot_id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub icon: String,
    #[serde(deserialize_with = "nullable")]
    pub color: String,
    #[serde(deserialize_with = "nullable")]
    pub kind: String,
}

/// One pending or answered folder access request inside `BotAccess`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct FolderAccessRequest {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub bot_id: String,
    #[serde(deserialize_with = "nullable")]
    pub path: String,
    #[serde(deserialize_with = "nullable")]
    pub write: bool,
    #[serde(deserialize_with = "nullable")]
    pub reason: String,
    #[serde(deserialize_with = "nullable")]
    pub status: String,
}

/// Response of `GET /api/bots/{id}/access`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct BotAccess {
    pub folder: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub folders: Vec<SharedFolder>,
    #[serde(deserialize_with = "nullable")]
    pub requests: Vec<FolderAccessRequest>,
    pub send_to: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub send_options: Vec<SendOption>,
    #[serde(deserialize_with = "nullable")]
    pub telegram: bool,
}

/// Paired Telegram user info.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PairedInfo {
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    pub username: Option<String>,
    pub linked_at: i64,
}

/// Single-use Telegram invite.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct InviteInfo {
    #[serde(deserialize_with = "nullable")]
    pub url: String,
    pub expires_at: i64,
    /// Matrix rows of `'1'` / `'#'` (dark module) and `'0'` / `' '` (light module).
    #[serde(deserialize_with = "nullable")]
    pub qr: Vec<String>,
}

/// One bot inside `PersonalTelegramStatus`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersonalTelegramBot {
    pub bot_id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub icon: String,
    #[serde(deserialize_with = "nullable")]
    pub color: String,
    pub paired: Option<PairedInfo>,
    pub invite: Option<InviteInfo>,
}

/// Optional error inside `TelegramStatus` / `PersonalTelegramStatus`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct TelegramError {
    #[serde(deserialize_with = "nullable")]
    pub code: String,
    #[serde(deserialize_with = "nullable")]
    pub message: String,
}

/// `GET /api/v1/telegram/personal/status` and mutation replies.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersonalTelegramStatus {
    #[serde(deserialize_with = "nullable")]
    pub state: String,
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    #[serde(deserialize_with = "nullable")]
    pub can_manage: bool,
    pub bot: Option<super::telegram::TelegramBotInfo>,
    #[serde(deserialize_with = "nullable")]
    pub accounts: Vec<super::telegram::TelegramAccount>,
    pub link: Option<InviteInfo>,
    pub error: Option<TelegramError>,
    #[serde(deserialize_with = "nullable")]
    pub bots: Vec<PersonalTelegramBot>,
}

/// Single quota window (e.g. `5h`, `weekly`) within a provider group (`GET /api/usage`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsageWindow {
    #[serde(deserialize_with = "nullable")]
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub label: String,
    #[serde(deserialize_with = "nullable")]
    pub used_fraction: f64,
    pub resets_at: Option<String>,
    pub multiplier: Option<String>,
}

/// Named group of quota windows for a provider (`GET /api/usage`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsageGroup {
    #[serde(deserialize_with = "nullable")]
    pub label: String,
    #[serde(deserialize_with = "nullable")]
    pub windows: Vec<UsageWindow>,
}

/// Headline window reference shown on the provider row/strip (`GET /api/usage`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UsageHeadline {
    #[serde(deserialize_with = "nullable")]
    pub group: String,
    #[serde(deserialize_with = "nullable")]
    pub window_id: String,
}

/// One provider item from `GET /api/usage`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsageProviderItem {
    #[serde(deserialize_with = "nullable")]
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub label: String,
    pub plan: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub status: String,
    pub message: Option<String>,
    pub fetched_at: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub can_refresh: bool,
    #[serde(deserialize_with = "nullable")]
    pub groups: Vec<UsageGroup>,
    pub headline: Option<UsageHeadline>,
}

/// Response of `GET /api/usage` and `POST /api/usage/refresh`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsageOverview {
    #[serde(deserialize_with = "nullable")]
    pub providers: Vec<UsageProviderItem>,
}

/// Single time-series sample in `GET /api/usage/history`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsageHistoryPoint {
    #[serde(deserialize_with = "nullable")]
    pub t: String,
    #[serde(deserialize_with = "nullable")]
    pub used_fraction: f64,
}

/// Response of `GET /api/usage/history`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsageHistory {
    #[serde(deserialize_with = "nullable")]
    pub points: Vec<UsageHistoryPoint>,
}

/// Response of `GET /api/v1/relay/status`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RelayStatus {
    #[serde(deserialize_with = "nullable")]
    pub state: String,
    pub relay_url: Option<String>,
    pub machine_name: Option<String>,
    pub last_error: Option<String>,
}

/// `GET` / `PUT /api/antigravity/quota-warmup`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct QuotaWarmupSettings {
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    pub model: Option<String>,
}

/// One model entry from `GET /api/models` for the Models & providers settings page.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ModelCatalogItem {
    #[serde(deserialize_with = "nullable")]
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub provider: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub status: String,
    #[serde(rename = "isActive", deserialize_with = "nullable")]
    pub is_active: bool,
    #[serde(rename = "contextWindowTokens")]
    pub context_window_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub reasoning: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiStateSaveOrigin {
    Sidebar,
    Usage,
    Tabs,
    Other,
}

/// Commands executed on the settings background thread.
pub enum Command {
    PatchBot {
        bot_id: String,
        patch: Value,
    },
    DeleteBot {
        bot_id: String,
        delete_folder: bool,
    },
    SetPrivate {
        bot_id: String,
        is_private: bool,
        confirm_name: Option<String>,
    },
    LoadPermissions {
        model: Option<String>,
    },
    LoadAccess {
        bot_id: String,
    },
    AddFolder {
        bot_id: String,
        path: String,
        write: bool,
    },
    RemoveFolder {
        bot_id: String,
        folder_id: String,
    },
    SetAccessSendTo {
        bot_id: String,
        via_bot_id: Option<String>,
    },
    AnswerAccessRequest {
        bot_id: String,
        request_id: String,
        answer: &'static str,
    },
    LoadMailbox {
        bot_id: String,
    },
    SaveMailbox {
        bot_id: String,
        input: MailboxInput,
    },
    CheckMailbox {
        bot_id: String,
    },
    LoadSchedules {
        bot_id: String,
    },
    CreateSchedule {
        bot_id: String,
        input: AutomationInput,
    },
    UpdateSchedule {
        bot_id: String,
        id: String,
        patch: AutomationPatch,
    },
    DeleteSchedule {
        bot_id: String,
        id: String,
    },
    RunSchedule {
        bot_id: String,
        id: String,
    },
    PreviewSchedule {
        seq: u64,
        schedule: Value,
    },
    LoadTelegram {
        /// Waits this long first: the status is polled while the dialog is open.
        after: std::time::Duration,
        poll: u64,
    },
    InviteTelegram {
        bot_id: String,
    },
    CancelInviteTelegram {
        bot_id: String,
    },
    UnpairTelegram {
        bot_id: String,
    },
    LoadUiState,
    PutUiState {
        base_revision: u64,
        patch: Value,
        origin: UiStateSaveOrigin,
    },
    /// `seq`, `days` and `epoch` come back unchanged in the reply: the status bar drops a reply
    /// that no longer matches what it asked for last.
    LoadUsageOverview {
        seq: u64,
    },
    RefreshUsageAll {
        seq: u64,
    },
    RefreshUsageProvider {
        provider: String,
        seq: u64,
    },
    LoadUsageHistory {
        provider: String,
        window: String,
        days: u32,
        since: Option<String>,
    },
    LoadRelayStatus,
    /// Which background processes of one session are running, for the status bar count.
    LoadSessionProcesses {
        session_id: String,
    },
    LoadQuotaWarmup,
    SaveQuotaWarmup(QuotaWarmupSettings),
    LoadModelsCatalog,
    LoadSessionMcp {
        session_id: String,
        refresh: bool,
    },
    LoadAutomations,
    LoadProjects,
    CreateAutomation {
        input: FullAutomationInput,
    },
    UpdateAutomation {
        id: String,
        input: FullAutomationInput,
    },
    ToggleAutomation {
        id: String,
        enabled: bool,
    },
    DeleteAutomation {
        id: String,
    },
    RunAutomation {
        id: String,
    },
    LoadAutomationRuns {
        id: String,
        limit: usize,
    },
    PreviewAutomationSchedule {
        seq: u64,
        schedule: Value,
    },
    LoadMemoryReflection,
    LoadMemoryRuns {
        limit: u32,
    },
    SaveMemorySettings(super::memory::ReflectionSettings),
    TriggerMemoryReflection,
    LoadMemories {
        seq: u64,
        query: super::memory::ListMemoriesQuery,
    },
    CreateMemory {
        input: super::memory::CreateMemoryInput,
    },
    UpdateMemory {
        id: String,
        patch: super::memory::UpdateMemoryInput,
    },
    DeleteMemory {
        id: String,
    },
    LoadTelegramSystem {
        seq: u64,
    },
    RunTelegramSystem {
        seq: u64,
        action: super::telegram::TelegramSystemAction,
    },
    LoadTelegramPersonalGlobal {
        seq: u64,
    },
    RunTelegramPersonalGlobal {
        seq: u64,
        action: super::telegram::TelegramPersonalAction,
    },
    LoadVoiceMessagesState {
        seq: u64,
    },
    LoadSpeechStatus {
        seq: u64,
    },
    RunSpeechAction {
        seq: u64,
        action: super::speech::SpeechAction,
    },
    RunSpeechTest {
        seq: u64,
    },
    LoadDevicesSettings {
        seq: u64,
    },
    RevokeRelayDevice {
        seq: u64,
        id: String,
    },
}

/// A command tagged with the dialog opening generation that issued it.
pub struct StampedCommand {
    pub generation: u64,
    pub command: Command,
}

/// A reply tagged with the dialog opening generation that issued the command.
#[derive(Debug)]
pub struct StampedReply {
    pub generation: u64,
    pub reply: Reply,
}

/// Replies delivered back to the UI thread.
#[derive(Debug)]
pub enum Reply {
    BotPatched {
        bot_id: String,
        result: Result<Bot, Refusal>,
    },
    BotDeleted {
        bot_id: String,
        result: Result<(), Refusal>,
    },
    PrivateSet {
        bot_id: String,
        result: Result<Bot, Refusal>,
    },
    Permissions(Result<Vec<PermissionInfo>, Refusal>),
    Access {
        bot_id: String,
        result: Result<BotAccess, Refusal>,
    },
    MailboxLoaded {
        bot_id: String,
        result: Result<MailboxInfo, Refusal>,
    },
    MailboxSaved {
        bot_id: String,
        result: Result<MailboxInfo, Refusal>,
    },
    MailboxChecked {
        bot_id: String,
        result: Result<(String, Option<MailboxInfo>), Refusal>,
    },
    SchedulesLoaded {
        bot_id: String,
        result: Result<Vec<Automation>, Refusal>,
    },
    ScheduleSaved {
        bot_id: String,
        is_edit: bool,
        result: Result<Automation, Refusal>,
    },
    ScheduleToggled {
        bot_id: String,
        id: String,
        result: Result<Automation, Refusal>,
    },
    ScheduleDeleted {
        bot_id: String,
        id: String,
        result: Result<(), Refusal>,
    },
    ScheduleRan {
        bot_id: String,
        id: String,
        result: Result<(), Refusal>,
    },
    SchedulePreviewed {
        seq: u64,
        result: Result<SchedulePreview, Refusal>,
    },
    Telegram {
        result: Result<PersonalTelegramStatus, Refusal>,
        /// Set on a status read: how many actions had run when it was asked for. An older one
        /// must not overwrite what an action answered.
        poll: Option<u64>,
    },
    UiStateLoaded(Result<UiState, Refusal>),
    UiStateSaved {
        origin: UiStateSaveOrigin,
        result: Result<UiState, Refusal>,
    },
    UsageOverviewLoaded {
        seq: u64,
        result: Result<UsageOverview, Refusal>,
    },
    UsageRefreshedAll {
        seq: u64,
        result: Result<UsageOverview, Refusal>,
    },
    UsageProviderRefreshed {
        provider: String,
        seq: u64,
        result: Result<UsageProviderItem, Refusal>,
    },
    UsageHistoryLoaded {
        provider: String,
        window: String,
        days: u32,
        result: Result<UsageHistory, Refusal>,
    },
    RelayStatusLoaded(Result<RelayStatus, Refusal>),
    SessionProcessesLoaded {
        session_id: String,
        /// The ids of the processes that are running.
        result: Result<Vec<String>, String>,
    },
    QuotaWarmupLoaded(Result<QuotaWarmupSettings, Refusal>),
    QuotaWarmupSaved(Result<QuotaWarmupSettings, Refusal>),
    ModelsCatalogLoaded(Result<Vec<ModelCatalogItem>, Refusal>),
    SessionMcpLoaded {
        session_id: String,
        result: Result<Vec<McpServer>, Refusal>,
    },
    AutomationsLoaded(Result<Vec<Automation>, Refusal>),
    ProjectsLoaded(Result<Vec<ProjectRecord>, Refusal>),
    AutomationSaved {
        is_edit: bool,
        result: Result<Automation, Refusal>,
    },
    AutomationToggled {
        id: String,
        result: Result<Automation, Refusal>,
    },
    AutomationDeleted {
        id: String,
        result: Result<(), Refusal>,
    },
    AutomationRan {
        id: String,
        result: Result<Run, Refusal>,
    },
    AutomationRunsLoaded {
        id: String,
        result: Result<Vec<Run>, Refusal>,
    },
    AutomationSchedulePreviewed {
        seq: u64,
        result: Result<SchedulePreview, Refusal>,
    },
    MemoryReflectionLoaded {
        settings: Result<super::memory::ReflectionSettings, Refusal>,
        runs: Result<Vec<super::memory::ReflectionRunRecord>, Refusal>,
    },
    MemoryRunsLoaded(Result<Vec<super::memory::ReflectionRunRecord>, Refusal>),
    MemorySettingsSaved(Result<super::memory::ReflectionSettings, Refusal>),
    MemoryReflectionTriggered(Result<bool, Refusal>),
    MemoriesLoaded {
        seq: u64,
        result: Result<Vec<super::memory::MemoryRecord>, Refusal>,
    },
    MemoryCreated(Result<super::memory::MemoryRecord, Refusal>),
    MemoryUpdated {
        id: String,
        result: Result<super::memory::MemoryRecord, Refusal>,
    },
    MemoryDeleted {
        id: String,
        result: Result<(), Refusal>,
    },
    TelegramSystemLoaded {
        seq: u64,
        result: Result<super::telegram::TelegramStatus, Refusal>,
    },
    TelegramSystemActed {
        seq: u64,
        is_test: bool,
        is_connect: bool,
        result: Result<super::telegram::TelegramStatus, Refusal>,
    },
    TelegramPersonalGlobalLoaded {
        seq: u64,
        result: Result<Option<PersonalTelegramStatus>, Refusal>,
    },
    TelegramPersonalGlobalActed {
        seq: u64,
        is_connect: bool,
        result: Result<Option<PersonalTelegramStatus>, Refusal>,
    },
    VoiceMessagesStateLoaded {
        seq: u64,
        result: Result<Option<String>, Refusal>,
    },
    SpeechStatusLoaded {
        seq: u64,
        result: Result<super::speech::SpeechStatus, Refusal>,
    },
    SpeechActionFinished {
        seq: u64,
        result: Result<super::speech::SpeechStatus, Refusal>,
    },
    SpeechTestFinished {
        seq: u64,
        result: Result<super::speech::SpeechTest, Refusal>,
    },
    DevicesSettingsLoaded {
        seq: u64,
        devices: Result<Vec<super::devices::RelayDevice>, Refusal>,
        relay: Result<RelayStatus, Refusal>,
    },
    RelayDeviceRevoked {
        seq: u64,
        id: String,
        result: Result<(), Refusal>,
    },
}
