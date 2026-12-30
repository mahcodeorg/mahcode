//! The app's state: what is loaded, what it asks the loader for, and how replies land. Chats,
//! drafts, sending and streaming are keyed by session id, so any session can be the open chat.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use rune::TextEdit;

mod chat;
mod order;
mod pairing;
mod rebuild;
mod replies;
mod select;
mod servers;
mod settings_actions;
mod switch;

pub use pairing::{PairStep, PairingFlow, default_device_name, pairing_platform};
pub use servers::{
    AddServerOutcome, RELAY_NOT_REMEMBERED, TOKEN_KEYCHAIN_SAVE_ERROR, TOKEN_NOT_REMEMBERED,
    TokenEdit, UpdateServerOutcome, token_read_error,
};
pub use switch::SwitchOutcome;

use super::composer_attachments::{ComposerThumbStore, PendingSend};
use super::kit::picker::PickerState;
use super::{app_settings, automations, overview, preferences, servers as servers_ui, sidebar};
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

/// Something to read or keep, off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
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
    },
    Models,
    Favorites,
    Engines,
    SetFavorites {
        ids: Vec<String>,
        previous: Vec<String>,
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
    /// The branch of a chat's folder.
    Branch {
        session_id: String,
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
    Save(Saved),
}

/// What came back.
#[derive(Debug)]
pub enum Reply {
    Bots(Result<Vec<Bot>, String>),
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
    BotForked {
        bot_id: String,
        result: Result<Box<Bot>, String>,
    },
    Models(Result<Vec<Model>, String>),
    Favorites(Result<Vec<String>, String>),
    Engines(Result<Vec<Engine>, String>),
    FavoritesSet {
        previous: Vec<String>,
        result: Result<(), String>,
    },
    ModelSet {
        session_id: String,
        previous: Option<String>,
        strategy: Option<&'static str>,
        result: Result<(), String>,
    },
    Preview {
        session_id: String,
        message_id: String,
        preview: Result<SwitchPreview, String>,
    },
    Branch {
        session_id: String,
        branch: Result<Option<String>, String>,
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
}

/// What the bot waits for the person to answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Attention {
    Question {
        call_id: String,
        question: String,
        options: Vec<String>,
    },
    Permission {
        call_id: String,
        tool: String,
        target: String,
    },
}

impl Attention {
    pub fn call_id(&self) -> &str {
        match self {
            Attention::Question { call_id, .. } | Attention::Permission { call_id, .. } => call_id,
        }
    }
}

/// A message held until the person says what a new model gets of the chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub message_id: String,
    pub preview: SwitchPreview,
    pub summarize: bool,
    pub submitting: bool,
    pub error: Option<String>,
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
    /// The selected bot's id.
    pub selected: Option<String>,
    /// A session the selected bot manages, open instead of the bot's own chat. It is read only.
    pub managed: Option<String>,
    pub overview: overview::Overview,
    pub preferences: preferences::Preferences,
    pub app_prefs: AppPrefs,
    pub app_settings: app_settings::AppSettingsState,
    pub automations: automations::AutomationsPageState,
    pub health: Option<HealthInfo>,
    pub sidebar: sidebar::SidebarUi,
    /// Server bar, menu, and dialog state (persists across `reset_for_server`).
    pub servers_ui: servers_ui::ServersUi,
    /// By session id.
    pub chats: HashMap<String, Chat>,
    /// Rows the person opened.
    pub expanded: HashSet<String>,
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
    /// Decoded 48x48 thumbnails for composer pictures.
    pub composer_thumbs: ComposerThumbStore,
    /// True while external files are dragged over the chat.
    pub composer_dragging: bool,
    /// Chats currently waiting for attachment uploads before sending.
    pub pending_send: HashMap<String, PendingSend>,
    pub(super) prepare_tx: Option<Sender<PrepareCommand>>,
    pub(super) upload_tx: Option<Sender<UploadCommand>>,
    /// The open chat's unsent text.
    pub draft: TextEdit,
    pub composer_focused: bool,
    /// Unsent text of the other chats, by session id.
    pub drafts: HashMap<String, String>,
    pub outbox: Outbox,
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

impl State {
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
            selected: None,
            managed: None,
            overview: overview::Overview::default(),
            preferences: preferences::Preferences::default(),
            app_prefs: AppPrefs::default(),
            app_settings: app_settings::AppSettingsState::default(),
            automations: automations::AutomationsPageState::default(),
            health: None,
            sidebar: sidebar::SidebarUi::default(),
            servers_ui: servers_ui::ServersUi::default(),
            chats: HashMap::new(),
            expanded: HashSet::new(),
            diff_ui: super::transcript::diff::DiffUiState::default(),
            rail: super::transcript::rail::RailState::default(),
            pictures: super::transcript::pictures::PictureStore::default(),
            viewer: None,
            process_log: None,
            attachments: HashMap::new(),
            composer_thumbs: ComposerThumbStore::default(),
            composer_dragging: false,
            pending_send: HashMap::new(),
            prepare_tx: None,
            upload_tx: None,
            draft: TextEdit::default(),
            composer_focused: false,
            drafts: HashMap::new(),
            outbox: Outbox::default(),
            online: false,
            lost: false,
            auth: AuthState::Ok,
            link: None,
            marks_read: false,
            clock_tick: 0,
            next_clock_at: None,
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
            token_vault: Arc::new(MemoryVault::new()),
            session_tokens: HashMap::new(),
            probes: HashMap::new(),
            probe_worker: None,
            server_error: None,
            confirm_switch: None,
            reopen: None,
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

    /// Drops the upload worker sender (e.g. when connected to fixtures).
    pub(crate) fn clear_uploads(&mut self) {
        self.upload_tx = None;
    }

    pub(super) fn ask(&self, request: Request) {
        // The loader outlives the window; a failed send only happens while quitting.
        let _ = self.requests.send(request);
    }

    pub fn bot(&self) -> Option<&Bot> {
        let id = self.selected.as_deref()?;
        self.bots.iter().find(|b| b.id == id)
    }

    /// The selected bot's own session: where its draft, sending and Stop go.
    pub fn own_session_id(&self) -> Option<String> {
        self.bot().map(|b| b.session_id.clone())
    }

    /// The session whose transcript is in front.
    pub fn chat_id(&self) -> Option<String> {
        self.managed.clone().or_else(|| self.own_session_id())
    }

    pub fn running(&self, session_id: &str) -> bool {
        is_running(session_id, &self.bots, &self.outbox, &self.overview.store)
    }

    pub fn chat(&self) -> Option<&Chat> {
        self.chats.get(&self.chat_id()?)
    }

    pub(crate) fn session_private(&self, session_id: &str) -> bool {
        self.bots
            .iter()
            .find(|b| b.session_id == session_id)
            .map_or_else(
                || {
                    self.overview
                        .store
                        .session(session_id)
                        .is_some_and(|s| s.private)
                },
                |b| b.private,
            )
    }

    pub(crate) fn is_child_session(&self, session_id: &str) -> bool {
        self.overview
            .store
            .session(session_id)
            .is_some_and(|s| s.parent_session_id.is_some())
    }

    pub(crate) fn session_model_ref(&self, session_id: &str) -> Option<&str> {
        self.bots
            .iter()
            .find(|b| b.session_id == session_id)
            .and_then(|b| b.selected_model.as_deref())
            .or_else(|| {
                self.overview
                    .store
                    .session(session_id)
                    .and_then(|s| s.selected_model.as_deref())
            })
    }

    pub(crate) fn session_model(&self, session_id: &str) -> Option<String> {
        self.session_model_ref(session_id).map(str::to_owned)
    }

    pub fn retry(&mut self) {
        self.bots_error = None;
        self.ask(Request::Bots);
        self.ask(Request::Health);
        self.ask(Request::BotOrder);
        self.ask(Request::Models);
    }

    pub fn restore(&mut self, saved: Saved) {
        self.drafts = saved.drafts.into_iter().collect();
        self.outbox.items = saved.outbox;
        self.app_prefs = saved.prefs;
        self.dark = self.app_prefs.theme.as_dark();
        super::app_settings::panels::sync_right_panel(&self.app_prefs, &mut self.overview);
    }

    pub(super) fn saved_snapshot(&self) -> Saved {
        let mut saved = Saved {
            drafts: self.drafts.clone().into_iter().collect(),
            outbox: self.outbox.items.clone(),
            prefs: self.app_prefs.clone(),
        };
        if let Some(session_id) = self.chat_id() {
            saved.drafts.insert(session_id, self.draft.text.clone());
        }
        saved.drafts.retain(|_, text| !text.is_empty());
        saved
    }

    pub(super) fn save(&self) {
        if !self.persists {
            return;
        }
        self.ask(Request::Save(self.saved_snapshot()));
    }
}
