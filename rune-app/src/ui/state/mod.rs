//! The app's state: what is loaded, what it asks the loader for, and how replies land. Chats,
//! drafts, sending and streaming are keyed by session id, so any session can be the open chat.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use rune::TextEdit;

mod chat;
mod layout_workspace;
mod order;
mod page;
mod pairing;
mod rebuild;
mod replies;
pub(in crate::ui) use replies::has_visible_running_subagent;
mod saved;
mod select;
mod servers;
pub mod session_actions;
mod session_info;
mod settings_actions;
mod switch;
mod tabs;
pub mod workspace_actions;
mod workspace_removal;

pub use pairing::{PairStep, PairingFlow, default_device_name, pairing_platform};
pub use servers::{
    AddServerOutcome, RELAY_NOT_REMEMBERED, TOKEN_KEYCHAIN_SAVE_ERROR, TOKEN_NOT_REMEMBERED,
    TokenEdit, UpdateServerOutcome, token_read_error,
};
pub(crate) use session_info::Role;
pub use switch::SwitchOutcome;

use super::composer_attachments::{ComposerThumbStore, PendingSend};
use super::kit::picker::PickerState;
use super::{
    app_settings, automations, memories, overview, preferences, servers as servers_ui, sidebar,
};
use crate::model::api::UtilityModelsPatch;
use crate::model::app_prefs::{AppPrefs, HealthInfo, SettingsSection, ThemePref};
use crate::model::auth::AuthState;
use crate::model::composer_attachments::ChatAttachments;
use crate::model::composer_prepare::PrepareCommand;
use crate::model::outbox::Outbox;
use crate::model::overview::types::UtilityModels;
use crate::model::probes::{Probe, ProbeTarget, ProbeWorker};
use crate::model::servers::{MemoryVault, ServerList, Token, TokenVault};
use crate::model::sidebar::order::{OrderMove, PendingMove, replay_moves};
use crate::model::sidebar::types::UiState;
use crate::model::store::Saved;
use crate::model::types::{AccessRequest, Bot, Engine, Model, Page, PermissionInfo, SwitchPreview};
use crate::model::uploads::UploadCommand;
use crate::model::wire::Command;
pub use chat::Chat;
use chat::is_running;
pub use page::ActivePage;

/// Something to read or keep, off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Combine {
        ticket: u64,
        query: crate::model::combine::Query,
    },
    Bots,
    Health,
    UtilityModels,
    PutUtilityModels {
        area: app_settings::UtilityArea,
        patch: UtilityModelsPatch,
    },
    UtilityConcurrency,
    SetUtilityConcurrency {
        limit: u32,
    },
    BotOrder,
    SaveBotOrder {
        base_revision: u64,
        base_order: Vec<String>,
        batch: Vec<PendingMove>,
    },
    Permissions {
        model: String,
    },
    ForkBot {
        bot_id: String,
        request: Box<crate::model::api::ForkBotRequest>,
        ticket: u64,
    },
    /// A project bot in `project_id`, or a personal bot without one.
    CreateBot {
        project_id: Option<String>,
        request: Box<crate::model::api::ForkBotRequest>,
        ticket: u64,
    },
    Models,
    RefreshModels,
    MentionCatalog {
        session_id: String,
        token: u64,
    },
    MentionFiles {
        session_id: String,
        workspace_id: String,
        query: String,
        limit: usize,
        token: u64,
    },
    Favorites,
    Engines,
    SetFavorites {
        ids: Vec<String>,
        previous: Vec<String>,
    },
    PinSession {
        session_id: String,
        pinned: bool,
        seq: u64,
    },
    RenameSession {
        session_id: String,
        title: String,
        seq: u64,
    },
    ArchiveSession {
        session_id: String,
        archived: bool,
        seq: u64,
    },
    MoveSession {
        session_id: String,
        workspace_id: String,
        seq: u64,
    },
    SetSessionRead {
        session_id: String,
        unread: bool,
        seq: u64,
    },
    ForkSession {
        session_id: String,
        seq: u64,
    },
    DeleteSession {
        session_id: String,
        bulk_id: Option<u64>,
    },
    SetModel {
        session_id: String,
        model: String,
        previous: Option<String>,
        /// The answer to the question about the history.
        strategy: Option<&'static str>,
    },
    /// Whether sending with `model` needs that question first.
    Preview {
        session_id: String,
        message_id: String,
        model: String,
    },
    /// Which utility model the chat's hand off uses.
    HandoffModel {
        session_id: String,
        ticket: u64,
    },
    /// Whether the session is being handed off.
    HandoffRecord {
        session_id: String,
    },
    /// The headline and clock of a summary for a model switch.
    Migration {
        session_id: String,
    },
    /// The branch of a chat's folder.
    Branch {
        session_id: String,
        seq: u64,
    },
    /// A personal bot's folder requests.
    Access {
        bot_id: String,
        session_id: String,
    },
    /// Running background processes for a chat.
    Processes {
        session_id: String,
    },
    /// Tail of a background process's log.
    ProcessLog {
        process_id: String,
        tail_bytes: usize,
    },
    /// Stop a killable running background process.
    ProcessKill {
        process_id: String,
    },
    Messages {
        session_id: String,
        before: Option<String>,
    },
    MarkRead {
        session_id: String,
    },
    WorkspaceLayout {
        workspace_id: String,
        seq: u64,
    },
    PatchWorkspace {
        workspace_id: String,
        patch: serde_json::Value,
        seq: u64,
    },
    DeleteWorkspace {
        workspace_id: String,
        force: bool,
        token: u64,
    },
    DeleteProject {
        project_id: String,
        token: u64,
    },
    CreateProject {
        token: u64,
        path: String,
        name: String,
    },
    CreateWorkspace {
        token: u64,
        project_id: String,
        fields: crate::model::create::api::WorkspaceFields,
    },
    /// Makes a draft's session, or finishes the one an earlier try made.
    CreateSession {
        key: String,
        token: u64,
        target: crate::model::create::Target,
        model: Option<String>,
        permission_mode: Option<crate::model::permissions::PermissionMode>,
        existing: Option<String>,
    },
    SessionPermission {
        session_id: String,
    },
    SetSessionPermission {
        session_id: String,
        permission_mode: Option<crate::model::permissions::PermissionMode>,
        seq: u64,
    },
    SaveWorkspaceLayout {
        workspace_id: String,
        seq: u64,
        request: crate::model::layout::PutLayoutRequest,
    },
    ChildSession {
        session_id: String,
        generation: u64,
        seq: u64,
        replace_only_when_persisted: bool,
    },
    ChildOlder {
        session_id: String,
        generation: u64,
        seq: u64,
        before: String,
    },
    Save(Saved),
    SaveHistory(crate::model::prompt_history::HistoryStore),
}

/// What came back.
#[derive(Debug)]
pub enum Reply {
    Combine {
        ticket: u64,
        query: crate::model::combine::Query,
        result: Result<crate::model::combine::Answer, String>,
    },
    Bots(Result<Vec<Bot>, String>),
    BotsFetched(std::time::Instant, Result<Vec<Bot>, String>),
    ModelsRefreshed(Result<Vec<Model>, String>),
    MentionCatalog {
        session_id: String,
        token: u64,
        result: Result<Vec<crate::model::mentions::MentionItem>, String>,
    },
    MentionFiles {
        session_id: String,
        token: u64,
        result: Result<Vec<crate::model::mentions::FileMatch>, String>,
    },
    Health(Result<Option<HealthInfo>, String>),
    UtilityModels(Result<UtilityModels, String>),
    UtilityModelsSaved {
        area: app_settings::UtilityArea,
        result: Result<UtilityModels, String>,
    },
    UtilityConcurrency(Result<Option<u32>, String>),
    UtilityConcurrencySaved(Result<u32, String>),
    BotOrder(Result<UiState, String>),
    BotOrderSaved {
        batch_len: usize,
        result: Result<UiState, String>,
    },
    Permissions {
        model: String,
        result: Result<Vec<PermissionInfo>, String>,
    },
    /// What a fork or create request came to.
    BotMade {
        ticket: u64,
        result: Result<Box<Bot>, String>,
    },
    Models(Result<Vec<Model>, String>),
    Favorites(Result<Vec<String>, String>),
    Engines(Result<Vec<Engine>, String>),
    FavoritesSet {
        previous: Vec<String>,
        result: Result<(), String>,
    },
    SessionPinned {
        session_id: String,
        seq: u64,
        result: Result<Box<crate::model::overview::types::Session>, String>,
    },
    SessionRenamed {
        session_id: String,
        seq: u64,
        result: Result<Box<crate::model::overview::types::Session>, String>,
    },
    SessionArchived {
        session_id: String,
        archived: bool,
        seq: u64,
        result: Result<Box<crate::model::overview::types::Session>, String>,
    },
    SessionMoved {
        session_id: String,
        seq: u64,
        result: Result<Box<crate::model::overview::types::Session>, String>,
    },
    SessionReadSet {
        session_id: String,
        unread: bool,
        seq: u64,
        result: Result<(), String>,
    },
    SessionForked {
        seq: u64,
        result: Result<Box<crate::model::overview::types::Session>, String>,
    },
    SessionDeleted {
        session_id: String,
        bulk_id: Option<u64>,
        result: Result<(), String>,
    },
    ModelSet {
        session_id: String,
        /// The model that was asked for: a failure only rolls back while it is still the value.
        model: String,
        previous: Option<String>,
        strategy: Option<&'static str>,
        result: Result<(), String>,
    },
    Preview {
        session_id: String,
        message_id: String,
        preview: Result<SwitchPreview, String>,
    },
    HandoffModel {
        ticket: u64,
        result: Result<crate::model::handoff::HandoffPreference, String>,
    },
    HandoffRecord {
        session_id: String,
        record: Result<crate::model::handoff::HandoffRecord, String>,
    },
    Migration {
        session_id: String,
        record: Result<crate::model::compaction::MigrationRecord, String>,
    },
    Branch {
        session_id: String,
        seq: u64,
        status: Result<Option<crate::model::git::GitStatus>, String>,
    },
    Access {
        session_id: String,
        requests: Result<Vec<AccessRequest>, String>,
    },
    Processes {
        session_id: String,
        processes: Result<Vec<crate::model::wire::BackgroundProcessWire>, String>,
    },
    ProcessLog {
        process_id: String,
        result: Result<crate::model::api_processes::ProcessLogResponse, String>,
    },
    ProcessKill {
        process_id: String,
        result: Result<crate::model::wire::BackgroundProcessWire, String>,
    },
    Messages {
        session_id: String,
        before: Option<String>,
        page: Result<Page, String>,
    },
    WorkspaceLayout {
        workspace_id: String,
        seq: u64,
        result: Result<crate::model::layout::LayoutDocument, String>,
    },
    WorkspacePatched {
        workspace_id: String,
        seq: u64,
        result: Result<Box<crate::model::sidebar::types::Workspace>, String>,
    },
    WorkspaceDeleted {
        workspace_id: String,
        token: u64,
        result: Result<(), crate::model::settings::types::Refusal>,
    },
    ProjectDeleted {
        project_id: String,
        token: u64,
        result: Result<Vec<String>, crate::model::settings::types::Refusal>,
    },
    ProjectCreated {
        token: u64,
        result: Result<Box<crate::model::sidebar::types::Project>, String>,
    },
    WorkspaceCreated {
        token: u64,
        result: Result<Box<crate::model::create::api::CreatedWorkspace>, String>,
    },
    SessionCreated {
        key: String,
        token: u64,
        result: Result<
            Box<crate::model::overview::types::Session>,
            crate::model::create::api::SessionFailure,
        >,
    },
    SessionPermission {
        session_id: String,
        result: Result<crate::model::permissions::SessionPermissionInfo, String>,
    },
    SessionPermissionSet {
        session_id: String,
        permission_mode: Option<crate::model::permissions::PermissionMode>,
        seq: u64,
        result: Result<(), String>,
    },
    WorkspaceLayoutSaved {
        workspace_id: String,
        seq: u64,
        result: Result<
            Result<crate::model::layout::LayoutDocument, crate::model::layout::LayoutDocument>,
            String,
        >,
    },
    ChildSession {
        session_id: String,
        generation: u64,
        seq: u64,
        replace_only_when_persisted: bool,
        result: Result<(Page, Option<Box<crate::model::overview::types::Session>>), String>,
    },
    ChildOlder {
        session_id: String,
        generation: u64,
        seq: u64,
        result: Result<Page, String>,
    },
}

/// A question the bot is waiting for the person to answer.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingQuestion {
    pub message_id: String,
    pub call_id: String,
    pub question: String,
    pub options: Vec<crate::model::wire::QuestionOption>,
    pub multi: bool,
    pub offline_error: bool,
}

/// Unsent selections and typed text for a [`PendingQuestion`], keyed by `call_id`.
#[derive(Clone, Debug)]
pub struct QuestionDraft {
    pub call_id: String,
    pub selected: Vec<usize>,
    pub free_text: TextEdit,
}

/// A permission request the bot or one of its subagents is waiting on.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingPermission {
    pub request_id: String,
    pub session_id: String,
    pub prompt_session_id: String,
    pub message_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub canonical_target: String,
    pub suggested_directory: String,
    pub capability: crate::model::wire::PermissionCapability,
    pub detail: Option<String>,
    pub offline_error: bool,
}

/// A message held until the person says what a new model gets of the chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub message_id: String,
    /// The model the daemon was asked about.
    pub model: String,
    pub preview: SwitchPreview,
    pub summarize: bool,
    pub submitting: bool,
    pub error: Option<String>,
}

/// The typed text and the files of a message that was built from them.
pub(super) struct HeldFiles {
    pub session_id: String,
    pub text: String,
    pub items: Vec<crate::model::composer_attachments::ComposerAttachment>,
}

pub struct State {
    pub bots: Vec<Bot>,
    pub bots_loaded: bool,
    pub bots_error: Option<String>,
    /// The bots' saved arranged order, by id.
    pub bot_order: Vec<String>,
    /// Revision of the last accepted `UiState` document.
    pub ui_state_revision: u64,
    /// Reorder moves shown optimistically while waiting for the daemon.
    pub pending_moves: Vec<PendingMove>,
    /// True while a `PUT /api/ui-state` batch is in flight.
    pub saving_order: bool,
    /// Last error message from a failed bot-order save (cleared on retry/dismiss).
    pub order_error: Option<String>,
    /// Transient toast notification shown at the bottom of the window.
    pub toast: Option<super::kit::Toast>,
    pub(super) toast_seq: u64,
    /// The toast on the clock and when it leaves, in the frame clock's seconds.
    pub(super) toast_due: Option<(u64, f64)>,
    pub models: Vec<Model>,
    /// The same, one per model: what the picker lists.
    pub choices: Vec<Model>,
    /// Base ids, in pin order; `None` until the daemon has said.
    pub favorites: Option<Vec<String>>,
    pub engines: Vec<Engine>,
    pub picker: PickerState,
    /// Workspace tab & split layout; the active tab of `active_group_id` is the focused chat.
    pub layout: Option<crate::model::layout::WorkspaceLayout>,
    pub layout_sync: crate::model::layout::sync::LayoutSync,
    pub tab_ui: tabs::TabUiState,
    pub(super) known_bot_sessions: HashSet<String>,
    pub(super) pruned_workspaces: HashSet<String>,
    pub(super) layout_seq: u64,
    pub(super) clock_now: f64,
    pub(super) stale_question_edit: rune::TextEdit,
    pub overview: overview::Overview,
    pub telemetry: crate::ui::telemetry::Telemetry,
    /// The overview card of a session that is not a bot's own chat.
    pub session_card: crate::ui::session_card::SessionCard,
    pub preferences: preferences::Preferences,
    pub app_prefs: AppPrefs,
    pub combine: super::combine::CombineUi,
    pub handoff: super::handoff::HandoffUi,
    pub branches: super::branch_picker::BranchUi,
    /// Where the long-running actions go; none without a daemon.
    pub actions: Option<Sender<crate::model::actions::Command>>,
    pub app_settings: app_settings::AppSettingsState,
    pub automations: automations::AutomationsPageState,
    pub active_page: ActivePage,
    pub memories: memories::MemoriesPageState,
    /// The first-start guide; while open it covers the window.
    pub onboarding: super::onboarding::Onboarding,
    pub status_bar: super::status_bar::StatusBarState,
    /// The phone drawer over the chat: where it is and what holds it.
    pub drawer: super::frame::Drawer,
    pub health: Option<HealthInfo>,
    pub sidebar: sidebar::SidebarUi,
    /// Server bar, menu, and dialog state (persists across `reset_for_server`).
    pub servers_ui: servers_ui::ServersUi,
    /// By session id.
    pub chats: HashMap<String, Chat>,
    /// Rows the person opened.
    pub expanded: HashSet<String>,
    /// The copy button that says "Copied" now.
    pub copied: Option<super::copy::Copied>,
    /// Diff card choices (closed, raw open, show all) and bounded prepared-diff cache.
    pub diff_ui: super::transcript::diff::DiffUiState,
    /// Position rail state for the chat currently on screen.
    pub rail: super::transcript::rail::RailState,
    /// Decoded picture cache and worker sender for transcript thumbnails and previews.
    pub pictures: super::transcript::pictures::PictureStore,
    /// The picture opened large, if any.
    pub viewer: Option<super::viewer::Viewer>,
    /// Open background process log viewer, if any.
    pub process_log: Option<super::process_log::ProcessLog>,
    /// Per-chat composer file/picture attachments.
    pub attachments: HashMap<String, ChatAttachments>,
    pub(crate) downloads: crate::ui::file_download::Downloads,
    /// Decoded 48x48 thumbnails for composer pictures.
    pub composer_thumbs: ComposerThumbStore,
    /// True while external files are dragged over the chat.
    pub composer_dragging: bool,
    /// Chats currently waiting for attachment uploads before sending.
    pub pending_send: HashMap<String, PendingSend>,
    /// Messages waiting for the daemon's word on a model switch, with the model asked about.
    pub(super) previewing: HashMap<String, String>,
    /// What was typed and attached for a message not on the wire yet, so that taking it back
    /// gives the box what it held.
    pub(super) held_files: HashMap<String, HeldFiles>,
    /// What gets the keyboard at the next poll: the question, or the message box after it.
    pub(super) switch_focus: Option<String>,
    pub(super) pin_seq: u64,
    pub(super) pin_pending: HashMap<String, (u64, Option<String>, Option<String>)>,
    pub(super) session_actions: session_actions::SessionActionState,
    pub(super) workspace_actions: workspace_actions::WorkspaceActionState,
    pub(super) prepare_tx: Option<Sender<PrepareCommand>>,
    pub(super) upload_tx: Option<Sender<UploadCommand>>,
    /// The open chat's unsent text.
    pub draft: TextEdit,
    pub composer_focused: bool,
    pub composer_menu: super::composer_menu::ComposerMenuState,
    pub permission_picker: super::permission_picker::PermissionPickerState,
    /// The session whose message box shows "More options".
    pub composer_more: Option<String>,
    /// The chat or draft whose `+` menu is open (phones only).
    pub attach_menu: Option<String>,
    /// Lets tests and pictures take a computer for a phone, or the reverse.
    pub touch_override: Option<bool>,
    pub session_permissions: HashMap<String, crate::model::permissions::SessionPermissionInfo>,
    pub(super) permission_seq: u64,
    pub(super) permission_pending: HashMap<String, super::permission_picker::PendingPermission>,
    /// Unsent text of the other chats, by session id.
    pub drafts: HashMap<String, String>,
    pub outbox: Outbox,
    /// Sessions that do not exist yet.
    pub new_sessions: super::draft::NewSessions,
    /// The model last picked on this server, which a new session starts with.
    pub last_model: Option<String>,
    /// The live connection is up.
    pub online: bool,
    /// It was up and broke, or never came up.
    pub lost: bool,
    /// Auth health for the connected server (ok, rejected token, or throttled).
    pub auth: AuthState,
    /// Commands for the live connection; none without a daemon.
    pub link: Option<Box<dyn Fn(Command)>>,
    /// Looking at a chat in a focused window marks it read.
    pub marks_read: bool,
    /// Bumped once per second by `ui::poll` while a live elapsed clock is visible.
    pub clock_tick: u64,
    /// Next `clock` value when the shared 1-second timer should fire (`None` when idle).
    pub next_clock_at: Option<f64>,
    /// Stack of open read-only child/attached-session overlays.
    pub child_stack: Vec<ChildRef>,
    /// Recorded descendant events for the chat in front.
    pub child_log: crate::model::child_event_log::ChildEventLog,
    /// Live state of the currently open child overlay.
    pub(in crate::ui) reopen_child: Option<crate::ui::subagent_overlay::Reconnect>,
    pub child_request_seq: u64,
    pub child_overlay: Option<crate::ui::subagent_overlay::ChildOverlayState>,
    pub focused: bool,
    /// Drafts and unconfirmed messages are written to disk.
    pub persists: bool,
    /// Named in the "cannot reach" screen.
    pub source_name: String,
    /// `None` follows the system.
    pub dark: Option<bool>,
    /// Monotonic counter bumped on every server switch so stale worker replies are ignored.
    pub generation: u64,
    /// Active per-server connection handle (socket + worker channel senders).
    pub connection: Option<crate::connection::Connection>,
    /// Saved server list and the path it came from (when persisting).
    pub servers: ServerList,
    pub servers_path: Option<PathBuf>,
    /// Id of the currently connected server (`None` for `--url`, `MAHCODE_URL`, or fixtures).
    pub active_server_id: Option<String>,
    /// Path of the current daemon's drafts/outbox file.
    pub saved_path: Option<PathBuf>,
    /// Allows persistence in headless tests using an isolated `XDG_STATE_HOME`.
    pub persist_in_headless: bool,
    /// True in headless runs and tests constructed outside `app_entry::run()`.
    pub headless: bool,
    /// Per-server token vault (in-memory by default so tests never touch the keychain).
    pub token_vault: Arc<dyn TokenVault>,
    /// Session-only tokens for servers with `remember_token: false`.
    pub session_tokens: HashMap<String, Token>,
    /// Last background health-probe result for each non-active server.
    pub probes: HashMap<String, Probe>,
    /// Optional background probe coordinator (never started automatically in headless mode).
    pub probe_worker: Option<ProbeWorker>,
    /// Last server add/edit/remove/connect error `(server_id, message)`.
    pub server_error: Option<(String, String)>,
    /// A switch that would drop this many attachments waits for a yes (`server_id`, count).
    pub confirm_switch: Option<(String, usize)>,
    /// The bot to open again once the bots are back after a reconnect.
    pub(super) reopen: Option<String>,
    /// The managed session that was open over it, to open again once its list is back.
    pub(in crate::ui) reopen_managed: Option<String>,
    /// Server id whose remembered token is currently being loaded off the UI thread.
    pub connecting_to: Option<String>,
    /// Active relay pairing flow (survives `reset_for_server` so `Success` stays visible).
    pub pairing: Option<PairingFlow>,
    pub(super) connect_seq: u64,
    pub(super) vault_worker: Option<servers::VaultWorker>,
    /// Updater used by `switch_server` to spawn the new connection's workers.
    pub updater: Option<crate::connection::Updater>,
    requests: Sender<Request>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildKind {
    Subagent,
    Attached,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildRef {
    pub session_id: String,
    pub agent: Option<String>,
    pub status: Option<crate::model::subagent::ChildStatus>,
    pub kind: ChildKind,
    pub opener_key: Option<String>,
}

impl State {
    pub fn close_overlays(&mut self) {
        self.downloads.cancel();
        self.attach_menu = None;
        self.session_card.close_overlays();
        self.close_all_child_overlays(None);
    }

    pub fn transcript_chat(&self, session_id: &str, overlay: bool) -> Option<&Chat> {
        if overlay {
            self.child_overlay
                .as_ref()
                .filter(|o| o.session_id == session_id)
                .map(|o| &o.chat)
        } else {
            self.chats.get(session_id)
        }
    }

    pub fn active_chat_title(&self) -> Option<String> {
        if let Some(bot) = self.bot() {
            return Some(bot.name.clone());
        }
        self.managed_session_id()
            .and_then(|id| self.overview.store.session(id))
            .map(|s| s.label())
    }

    pub fn new(source_name: String, requests: Sender<Request>) -> State {
        State {
            bots: Vec::new(),
            bots_loaded: false,
            bots_error: None,
            bot_order: Vec::new(),
            ui_state_revision: 0,
            pending_moves: Vec::new(),
            saving_order: false,
            order_error: None,
            toast: None,
            toast_seq: 0,
            toast_due: None,
            models: Vec::new(),
            choices: Vec::new(),
            favorites: None,
            engines: Vec::new(),
            picker: PickerState::default(),
            layout: None,
            layout_sync: crate::model::layout::sync::LayoutSync::default(),
            tab_ui: tabs::TabUiState::default(),
            known_bot_sessions: HashSet::new(),
            pruned_workspaces: HashSet::new(),
            layout_seq: 0,
            clock_now: 0.0,
            stale_question_edit: rune::TextEdit::default(),
            overview: overview::Overview::default(),
            session_card: Default::default(),
            telemetry: Default::default(),
            preferences: preferences::Preferences::default(),
            app_prefs: AppPrefs::default(),
            combine: Default::default(),
            handoff: Default::default(),
            branches: Default::default(),
            actions: None,
            app_settings: app_settings::AppSettingsState::default(),
            automations: automations::AutomationsPageState::default(),
            active_page: ActivePage::default(),
            memories: memories::MemoriesPageState::default(),
            onboarding: Default::default(),
            status_bar: super::status_bar::StatusBarState::default(),
            drawer: super::frame::Drawer::default(),
            health: None,
            sidebar: sidebar::SidebarUi::default(),
            servers_ui: servers_ui::ServersUi::default(),
            chats: HashMap::new(),
            expanded: HashSet::new(),
            copied: None,
            diff_ui: super::transcript::diff::DiffUiState::default(),
            rail: super::transcript::rail::RailState::default(),
            pictures: super::transcript::pictures::PictureStore::default(),
            viewer: None,
            process_log: None,
            attachments: HashMap::new(),
            downloads: Default::default(),
            composer_thumbs: ComposerThumbStore::default(),
            composer_dragging: false,
            pending_send: HashMap::new(),
            previewing: HashMap::new(),
            held_files: HashMap::new(),
            switch_focus: None,
            pin_seq: 0,
            pin_pending: HashMap::new(),
            session_actions: session_actions::SessionActionState::default(),
            workspace_actions: Default::default(),
            prepare_tx: None,
            upload_tx: None,
            draft: TextEdit::default(),
            composer_focused: false,
            composer_menu: super::composer_menu::ComposerMenuState::default(),
            permission_picker: super::permission_picker::PermissionPickerState::default(),
            composer_more: None,
            attach_menu: None,
            touch_override: None,
            session_permissions: HashMap::new(),
            permission_seq: 0,
            permission_pending: HashMap::new(),
            drafts: HashMap::new(),
            outbox: Outbox::default(),
            new_sessions: Default::default(),
            last_model: None,
            online: false,
            lost: false,
            auth: AuthState::Ok,
            link: None,
            marks_read: false,
            clock_tick: 0,
            next_clock_at: None,
            child_stack: Vec::new(),
            child_log: crate::model::child_event_log::ChildEventLog::default(),
            reopen_child: None,
            child_request_seq: 0,
            child_overlay: None,
            focused: false,
            persists: false,
            source_name,
            dark: None,
            generation: 0,
            connection: None,
            servers: ServerList::default(),
            servers_path: None,
            active_server_id: None,
            saved_path: None,
            persist_in_headless: false,
            headless: true,
            token_vault: Arc::new(MemoryVault::new()),
            session_tokens: HashMap::new(),
            probes: HashMap::new(),
            probe_worker: None,
            server_error: None,
            confirm_switch: None,
            reopen: None,
            reopen_managed: None,
            connecting_to: None,
            pairing: None,
            connect_seq: 0,
            vault_worker: None,
            updater: None,
            requests,
        }
    }

    /// Applies a background health-probe result. Returns `true` only when the value changed.
    pub fn apply_probe(&mut self, id: String, result: Probe) -> bool {
        if self.probes.get(&id) == Some(&result) {
            return false;
        }
        self.probes.insert(id, result);
        true
    }

    /// Sends the current non-active probeable servers to the probe worker, if running.
    pub fn sync_probes(&self) {
        let Some(worker) = &self.probe_worker else {
            return;
        };
        let targets = self
            .servers
            .servers
            .iter()
            .filter(|s| self.active_server_id.as_deref() != Some(s.id.as_str()))
            .filter(|s| !s.is_relay())
            .map(|s| {
                let token = self.session_tokens.get(&s.id).cloned();
                ProbeTarget::from_server(s, token)
            })
            .collect();
        worker.set_targets(targets);
    }

    /// Replaces the loader request sender when a new connection starts.
    pub(crate) fn set_requests(&mut self, tx: Sender<Request>) {
        self.requests = tx;
    }

    #[doc(hidden)]
    pub fn connect_file_downloads(
        &mut self,
        source: crate::model::source::Source,
        updater: crate::connection::Updater,
    ) {
        self.downloads.connect(source, updater);
    }

    /// Drops the upload worker sender (e.g. when connected to fixtures).
    pub(crate) fn clear_uploads(&mut self) {
        self.upload_tx = None;
    }

    pub(super) fn ask(&self, request: Request) {
        // The loader outlives the window; a failed send only happens while quitting.
        let _ = self.requests.send(request);
    }

    pub fn bot(&self) -> Option<&Bot> {
        let id = self.selected_bot_id()?;
        self.bots.iter().find(|b| b.id == id)
    }

    pub fn chat(&self) -> Option<&Chat> {
        self.chats.get(&self.chat_id()?)
    }

    pub fn retry(&mut self) {
        self.bots_error = None;
        self.ask(Request::Bots);
        self.ask(Request::Health);
        self.ask(Request::BotOrder);
        self.ask(Request::Models);
    }

    pub fn retry_sidebar(&mut self) {
        self.retry();
        self.sidebar
            .ask(crate::model::sidebar::worker::Command::RefreshAll);
    }
}
