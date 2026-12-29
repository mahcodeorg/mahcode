//! The app's state: what is loaded, what it asks the loader for, and how replies land. Chats,
//! drafts, sending and streaming are keyed by session id, so any session can be the open chat.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use rune::TextEdit;

mod chat;
mod replies;

use super::composer_attachments::{ComposerThumbStore, PendingSend};
use super::kit::picker::PickerState;
use super::{app_settings, overview, preferences, sidebar};
use crate::model::api::{Client, UtilityModelsPatch};
use crate::model::app_prefs::{AppPrefs, HealthInfo, SettingsSection, ThemePref};
use crate::model::composer_attachments::{ChatAttachments, UploadPhase};
use crate::model::composer_prepare::PrepareCommand;
use crate::model::outbox::Outbox;
use crate::model::overview::types::UtilityModels;
use crate::model::servers::{self, MemoryVault, ServerList, Token, TokenVault};
use crate::model::sidebar::order::{OrderMove, PendingMove, replay_moves};
use crate::model::sidebar::types::UiState;
use crate::model::source::Source;
use crate::model::store::{self, Saved};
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

/// Result of attempting to switch to another server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchOutcome {
    Switched,
    AlreadyActive,
    NotFound,
    /// Attachments are waiting or uploading; call `switch_server_anyway` to proceed.
    PendingAttachments {
        count: usize,
    },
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
    pub health: Option<HealthInfo>,
    pub sidebar: sidebar::SidebarUi,
    /// By session id.
    pub chats: HashMap<String, Chat>,
    /// Rows the person opened.
    pub expanded: HashSet<String>,
    /// Diff card choices (closed, raw open, show all) and bounded prepared-diff cache.
    pub diff_ui: super::transcript::diff::DiffUiState,
    /// Decoded picture cache and worker sender for transcript thumbnails and previews.
    pub pictures: super::transcript::pictures::PictureStore,
    /// The picture opened large, if any.
    pub viewer: Option<super::viewer::Viewer>,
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
    /// Non-recoverable auth or rate-limit refusal status (e.g. 401 or 429) from the socket.
    pub auth_problem: Option<u16>,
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
            health: None,
            sidebar: sidebar::SidebarUi::default(),
            chats: HashMap::new(),
            expanded: HashSet::new(),
            diff_ui: super::transcript::diff::DiffUiState::default(),
            pictures: super::transcript::pictures::PictureStore::default(),
            viewer: None,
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
            auth_problem: None,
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
            updater: None,
            requests,
        }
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
    }

    pub(super) fn saved_snapshot(&self) -> Saved {
        let mut saved = Saved {
            drafts: self.drafts.clone().into_iter().collect(),
            outbox: self.outbox.items.clone(),
            prefs: self.app_prefs.clone(),
        };
        if let Some(session_id) = self.own_session_id() {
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

    /// Number of attachments waiting or actively uploading across all chats.
    pub fn pending_attachments_count(&self) -> usize {
        self.attachments
            .values()
            .flat_map(|a| a.items.iter())
            .filter(|item| {
                matches!(
                    item.phase,
                    UploadPhase::Preparing | UploadPhase::Ready | UploadPhase::Uploading
                )
            })
            .count()
    }

    /// Switches to another saved server unless attachments are waiting or uploading.
    pub fn switch_server(&mut self, id: &str) -> SwitchOutcome {
        if !self.servers.servers.iter().any(|s| s.id == id) {
            return SwitchOutcome::NotFound;
        }
        if self.active_server_id.as_deref() == Some(id) {
            return SwitchOutcome::AlreadyActive;
        }
        let count = self.pending_attachments_count();
        if count > 0 {
            return SwitchOutcome::PendingAttachments { count };
        }
        self.switch_server_anyway(id)
    }

    /// Switches to another saved server immediately, discarding pending attachments.
    /// Saves the old server's drafts/outbox, stops its connection, clears all per-server state,
    /// preserves window theme, bumps `generation`, and starts a fresh connection.
    pub fn switch_server_anyway(&mut self, id: &str) -> SwitchOutcome {
        let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return SwitchOutcome::NotFound;
        };
        if self.active_server_id.as_deref() == Some(id) {
            return SwitchOutcome::AlreadyActive;
        }
        // Persist old server state synchronously before tearing down its connection.
        if self.persists
            && let Some(path) = &self.saved_path
        {
            let _ = store::save(path, &self.saved_snapshot());
        }
        // End the old connection before replacing channels or clearing state.
        self.link = None;
        self.connection.take();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;

        self.servers.select(&server.id);
        self.active_server_id = Some(server.id.clone());
        if let Some(path) = &self.servers_path {
            let _ = servers::save(path, &self.servers);
        }

        let token =
            servers::resolve_token(self.token_vault.as_ref(), &self.session_tokens, &server)
                .ok()
                .flatten();
        let source = Source::Daemon(Client::with_token(&server.base_url, token));

        let kept_prefs = self.app_prefs.clone();
        let kept_dark = self.dark;
        self.reset_for_server(server.name.clone());

        if let Some(updater) = self.updater.clone() {
            let conn = crate::connection::start_with_updater(
                updater,
                self,
                source,
                Some(&server),
                generation,
                crate::connection::StartOptions {
                    headless: rune::is_headless(),
                    ..crate::connection::StartOptions::default()
                },
            );
            self.connection = Some(conn);
        }
        // Theme stays with the app window across server switches.
        self.app_prefs = kept_prefs;
        self.dark = kept_dark;
        SwitchOutcome::Switched
    }

    fn reset_for_server(&mut self, source_name: String) {
        self.bots.clear();
        self.bots_loaded = false;
        self.bots_error = None;
        self.bot_order.clear();
        self.ui_state_revision = 0;
        self.pending_moves.clear();
        self.saving_order = false;
        self.order_error = None;
        self.toast = None;
        self.toast_due = None;
        self.models.clear();
        self.choices.clear();
        self.favorites = None;
        self.engines.clear();
        self.picker = PickerState::default();
        self.selected = None;
        self.managed = None;
        self.overview = overview::Overview::default();
        self.preferences = preferences::Preferences::default();
        self.app_settings = app_settings::AppSettingsState::default();
        self.health = None;
        self.sidebar = sidebar::SidebarUi::default();
        self.chats.clear();
        self.expanded.clear();
        self.diff_ui.clear();
        self.pictures.reset();
        self.viewer = None;
        self.attachments.clear();
        self.composer_dragging = false;
        self.pending_send.clear();
        self.upload_tx = None;
        self.draft = TextEdit::default();
        self.composer_focused = false;
        self.drafts.clear();
        self.outbox = Outbox::default();
        self.online = false;
        self.lost = false;
        self.auth_problem = None;
        self.link = None;
        self.source_name = source_name;
    }

    /// Opens the global Settings window/overlay, optionally jumping to `section`.
    pub fn open_app_settings(&mut self, section: Option<SettingsSection>) {
        self.app_settings.open = true;
        if let Some(sec) = section {
            self.app_settings.section = sec;
        }
        self.app_settings.phone_menu = false;
        if self.health.is_none() {
            self.ask(Request::Health);
        }
        if self.app_settings.section == SettingsSection::Utility {
            self.load_utility_settings();
        }
    }

    pub fn close_app_settings(&mut self) {
        self.app_settings.open = false;
        self.app_settings.phone_menu = false;
        self.app_settings.utility_picker.open = false;
        self.app_settings.utility_picker_section = None;
        self.app_settings.utility_limit_open = false;
    }

    pub fn select_app_settings_section(&mut self, section: SettingsSection) {
        self.app_settings.section = section;
        self.app_settings.phone_menu = false;
        self.app_settings.utility_picker.open = false;
        self.app_settings.utility_picker_section = None;
        self.app_settings.utility_limit_open = false;
        if section == SettingsSection::Utility {
            self.load_utility_settings();
        }
    }

    pub fn load_utility_settings(&mut self) {
        self.app_settings.utility_error = None;
        self.ask(Request::UtilityModels);
        self.ask(Request::UtilityConcurrency);
    }

    pub fn save_utility_models(
        &mut self,
        area: app_settings::UtilityArea,
        patch: UtilityModelsPatch,
    ) {
        if self.app_settings.utility_saving || !self.app_settings.utility_loaded {
            return;
        }
        self.app_settings.utility_saving = true;
        self.app_settings.utility_status = None;
        self.app_settings.utility_error = None;
        self.ask(Request::PutUtilityModels { area, patch });
    }

    pub fn save_utility_concurrency(&mut self, limit: u32) {
        if self.app_settings.utility_saving || !self.app_settings.utility_loaded {
            return;
        }
        self.app_settings.utility_saving = true;
        self.app_settings.utility_status = None;
        self.app_settings.utility_error = None;
        self.app_settings.utility_limit_open = false;
        self.ask(Request::SetUtilityConcurrency { limit });
    }

    pub fn set_theme_pref(&mut self, theme: ThemePref) {
        self.app_prefs.theme = theme;
        self.dark = theme.as_dark();
        self.save();
    }

    /// Parks the open chat's draft and takes up `session_id`'s.
    fn swap_draft(&mut self, session_id: Option<&str>) {
        if let Some(open) = self.own_session_id() {
            self.drafts.insert(open, self.draft.text.clone());
        }
        let text = session_id.and_then(|id| self.drafts.remove(id));
        self.draft = TextEdit::new(text.unwrap_or_default());
    }

    /// Opens a bot's chat and reads its latest page; an already loaded chat shows meanwhile.
    pub fn select(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let (session_id, private) = (bot.session_id.clone(), bot.private);
        let opened = self.selected.as_deref() != Some(bot_id);
        let was_managed = self.managed.take().is_some();
        if opened {
            self.overview.list_open = false;
            self.overview.deleting = None;
            self.close_compaction_live();
            self.picker.open = false;
            self.diff_ui.clear();
            self.composer_dragging = false;
            self.swap_draft(Some(&session_id));
            self.selected = Some(bot_id.to_owned());
        }
        // A private chat is never asked for.
        if private {
            self.watch();
            return;
        }
        if opened {
            if self.bot().is_some_and(Bot::personal) {
                self.ask(Request::Access {
                    bot_id: bot_id.to_owned(),
                    session_id: session_id.clone(),
                });
            }
            self.ask(Request::Branch {
                session_id: session_id.clone(),
            });
        }
        let chat = self.chats.entry(session_id.clone()).or_default();
        if opened {
            chat.at_bottom = true;
            chat.unseen = false;
        }
        if opened || !chat.loaded || chat.error.is_some() {
            chat.error = None;
            self.reload(&session_id);
        }
        if opened {
            self.load_processes(&session_id);
        }
        if opened || was_managed {
            self.watch();
            self.mark_read_if_unread();
        }
    }

    /// Opens a managed session over the bot's chat, which keeps its place underneath.
    pub fn open_managed(&mut self, session_id: &str) {
        let Some(private) = self.overview.store.session(session_id).map(|s| s.private) else {
            return;
        };
        self.overview.list_open = false;
        // A panel over the chat would hide what was asked for.
        self.overview.set_open(overview::Place::Over, false);
        self.managed = Some(session_id.to_owned());
        // The picker is the bot's, which is now out of reach.
        self.picker.open = false;
        // A private chat is never asked for.
        if !private {
            self.read_chat(session_id);
            self.load_processes(session_id);
        }
        self.watch();
    }

    /// Back to the bot.
    pub fn close_managed(&mut self) {
        self.managed = None;
        self.watch();
        self.mark_read_if_unread();
    }

    /// Reads a chat's latest page; what is loaded shows meanwhile.
    pub(super) fn read_chat(&mut self, session_id: &str) {
        let chat = self.chats.entry(session_id.to_owned()).or_default();
        chat.error = None;
        self.reload(session_id);
    }

    pub fn reload_chat(&mut self) {
        if let Some(id) = self.chat_id() {
            self.read_chat(&id);
        }
    }

    /// Loads running background processes for `session_id`, at most one request at a time.
    pub(super) fn load_processes(&mut self, session_id: &str) {
        let chat = self.chats.entry(session_id.to_owned()).or_default();
        if chat.loading_processes {
            return;
        }
        chat.loading_processes = true;
        self.ask(Request::Processes {
            session_id: session_id.to_owned(),
        });
    }

    /// Reads a chat's latest page again.
    pub(super) fn reload(&mut self, session_id: &str) {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        if chat.loading {
            chat.stale = true;
            return;
        }
        chat.loading = true;
        self.ask(Request::Messages {
            session_id: session_id.to_owned(),
            before: None,
        });
    }

    /// Back to the list, in the one-column layout.
    pub fn deselect(&mut self) {
        self.close_compaction_live();
        self.picker.open = false;
        self.swap_draft(None);
        self.selected = None;
        self.managed = None;
        self.diff_ui.clear();
        self.watch();
    }

    /// Asks for the page before the oldest loaded message, once at a time.
    pub fn load_older(&mut self) -> bool {
        self.chat_id().is_some_and(|id| self.load_older_of(&id))
    }

    /// The same for one chat: the bot's stays laid out under a managed session.
    pub(super) fn load_older_of(&mut self, session_id: &str) -> bool {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return false;
        };
        if chat.loading || !chat.loaded || chat.error.is_some() || !chat.transcript.has_more {
            return false;
        }
        let before = chat.transcript.oldest_id().map(str::to_owned);
        chat.loading = true;
        self.ask(Request::Messages {
            session_id: session_id.to_owned(),
            before,
        });
        true
    }

    /// Retries an older page that failed.
    pub fn retry_older(&mut self) {
        if let Some(chat) = self.chat_id().and_then(|id| self.chats.get_mut(&id)) {
            chat.error = None;
        }
        self.load_older();
    }

    /// Opens the chat of the bot that owns `session_id`, as a card's arrow does.
    pub fn open_session(&mut self, session_id: &str) {
        if let Some(id) = self
            .bots
            .iter()
            .find(|b| b.session_id == session_id)
            .map(|b| b.id.clone())
        {
            self.select(&id);
        } else {
            self.open_managed(session_id);
        }
    }

    pub(super) fn rebuild(&mut self, session_id: &str) {
        if let Some(chat) = self.chats.get_mut(session_id) {
            chat.rebuild(session_id, &self.bots, &self.outbox, &self.overview.store);
        }
        if self.chat_id().as_deref() == Some(session_id) {
            self.prefetch_diffs(session_id);
        }
    }

    /// Queues all diff calls in `session_id`'s open turns that are not ready yet,
    /// ordered nearest to the currently visible rows first.
    pub(super) fn prefetch_diffs(&self, session_id: &str) {
        if self.diff_ui.disabled {
            return;
        }
        let Some(chat) = self.chats.get(session_id) else {
            return;
        };
        let anchor = chat
            .visible_rows
            .as_ref()
            .map(|r| r.start + r.end.saturating_sub(r.start) / 2)
            .unwrap_or_else(|| chat.rows.len().saturating_sub(1));
        let cache = self.diff_ui.cache.borrow();
        let mut items: Vec<(usize, super::transcript::diff::PrefetchItem)> = Vec::new();
        for (idx, row) in chat.rows.iter().enumerate() {
            if let crate::model::rows::RowKind::Tool { call, .. } = &row.kind
                && super::transcript::diff::is_diff_tool_name(&call.tool_name)
            {
                let call_id = if call.id.is_empty() {
                    row.key.as_str()
                } else {
                    call.id.as_str()
                };
                if !cache.needs_prepare(call_id) {
                    continue;
                }
                items.push((
                    idx.abs_diff(anchor),
                    super::transcript::diff::PrefetchItem {
                        call_id: call_id.to_owned(),
                        tool_name: call.tool_name.clone(),
                        args: call.arguments.clone(),
                    },
                ));
            }
        }
        drop(cache);
        if items.is_empty() {
            return;
        }
        items.sort_by_key(|(dist, _)| *dist);
        self.diff_ui
            .prefetch(items.into_iter().map(|(_, item)| item).collect());
    }

    /// Rebuilds the chats whose running state is no longer what their rows were built from.
    pub(super) fn settle_running(&mut self) {
        for (session_id, chat) in &mut self.chats {
            let store = &self.overview.store;
            if chat.loaded
                && chat.running != is_running(session_id, &self.bots, &self.outbox, store)
            {
                chat.rebuild(session_id, &self.bots, &self.outbox, store);
            }
        }
    }

    /// Opens or folds a turn's steps.
    pub fn toggle_turn(&mut self, fold: &str) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if let Some(chat) = self.chats.get_mut(&session_id)
            && !chat.open_turns.remove(fold)
        {
            chat.open_turns.insert(fold.to_owned());
        }
        self.rebuild(&session_id);
    }

    pub fn toggle(&mut self, key: &str) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
    }

    /// The bot order currently displayed: saved order with any queued moves replayed.
    pub fn displayed_bot_order(&self) -> Vec<String> {
        if self.pending_moves.is_empty() {
            self.bot_order.clone()
        } else {
            replay_moves(&self.bot_order, &self.pending_moves)
        }
    }

    /// Shows a reorder move at once and queues it to be saved one batch at a time.
    pub fn move_bot(&mut self, mv: OrderMove, known: Vec<String>) {
        self.pending_moves.push(PendingMove { mv, known });
        self.sort_bots();
        self.flush_bot_order();
    }

    fn flush_bot_order(&mut self) {
        if self.saving_order || self.pending_moves.is_empty() {
            return;
        }
        self.saving_order = true;
        let batch = self.pending_moves.clone();
        self.ask(Request::SaveBotOrder {
            base_revision: self.ui_state_revision,
            base_order: self.bot_order.clone(),
            batch,
        });
    }
}
