//! The app's state: what is loaded, what it asks the loader for, and how replies land. Chats,
//! drafts, sending and streaming are keyed by session id, so any session can be the open chat.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

use rune::TextEdit;

use super::kit::picker::PickerState;
use super::{overview, preferences, sidebar, time};
use crate::model::outbox::{Outbox, Outgoing, SendState};
use crate::model::overview::store::Store;
use crate::model::picker;
use crate::model::rows::{self, Delivery, Row};
use crate::model::sidebar::order::{OrderMove, PendingMove, replay_moves, sort_by_order};
use crate::model::sidebar::types::UiState;
use crate::model::store::Saved;
use crate::model::transcript::Transcript;
use crate::model::types::{AccessRequest, Bot, Engine, Model, Page, PermissionInfo, SwitchPreview};
use crate::model::wire::{Command, WaitingMessage};

/// Something to read or keep, off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Bots,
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

/// One chat as far as it is loaded.
pub struct Chat {
    pub transcript: Transcript,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub loading: bool,
    /// Something changed while the latest page was being read: read it once more.
    pub stale: bool,
    pub error: Option<String>,
    /// Bumped whenever rows are inserted or replaced, so the list rereads their keys.
    pub revision: u64,
    /// Turns the person opened.
    pub open_turns: HashSet<String>,
    pub access: Vec<AccessRequest>,
    /// The daemon's list of messages the running turn has not taken.
    pub waiting: Vec<WaitingMessage>,
    pub attention: Option<Attention>,
    /// What a failed model request says while it waits to be repeated.
    pub retrying: Option<String>,
    /// The last error the turn ended with.
    pub failure: Option<String>,
    /// Words a summary has produced so far.
    pub summary_words: u64,
    /// Structured summary progress (stage, words, retry, queued) from live events.
    pub summary_progress: crate::model::compaction::SummaryProgress,
    /// When the running summary/compaction started (epoch ms), if known.
    pub summary_started_at_ms: Option<i64>,
    /// Live activity phase for the status line at the end of the transcript.
    pub phase: Option<crate::model::activity::StreamPhase>,
    /// Timestamp (epoch ms) of the last stream event in this chat.
    pub last_event_at_ms: Option<i64>,
    /// Timestamp (epoch ms) when the current turn started running.
    pub turn_started_at_ms: Option<i64>,
    /// Active running tool calls tracked for O(1) `derive_activity` without scanning rows.
    pub running_tools: Vec<crate::model::activity::RunningTool>,
    /// Running background subagent sessions reported via `subagent_spawned` / `subagent_completed`.
    pub background_subagents: Vec<crate::model::activity::BackgroundSubagent>,
    /// Running background processes reported via `process_started` / `process_finished`.
    pub background_processes: Vec<crate::model::activity::BackgroundProcess>,
    /// True while a `GET /api/sessions/{id}/processes` request is in flight for this chat.
    pub loading_processes: bool,
    /// A `process_started`/`process_finished` event arrived while loading processes; refetch once.
    pub processes_stale: bool,
    /// Provider retry state for `derive_activity`.
    pub activity_retry: Option<(u32, u32, u64, String, i64)>,
    /// Call/process IDs for which the expandable details drawer was opened (`openFor`).
    pub activity_details_open_for: Vec<String>,
    /// Message id whose streamed thinking/content lengths are tracked below.
    pub streaming_message_id: Option<String>,
    /// Byte/char length of the current step's streamed thinking text.
    pub streaming_thinking_len: usize,
    /// Byte/char length of the current step's streamed content text.
    pub streaming_content_len: usize,
    pub branch: Option<String>,
    /// The question a model switch puts before a message.
    pub switch: Option<Switch>,
    /// Stop was pressed and the daemon has not said it stopped yet.
    pub stopping: bool,
    /// The view shows the end of the chat.
    pub at_bottom: bool,
    /// Something arrived while the view was scrolled up.
    pub unseen: bool,
    /// The daemon was working on the last turn when the rows were built.
    pub(super) running: bool,
}

impl Default for Chat {
    fn default() -> Chat {
        Chat {
            transcript: Transcript::default(),
            rows: Vec::new(),
            loaded: false,
            loading: false,
            stale: false,
            error: None,
            revision: 0,
            open_turns: HashSet::new(),
            access: Vec::new(),
            waiting: Vec::new(),
            attention: None,
            retrying: None,
            failure: None,
            summary_words: 0,
            summary_progress: crate::model::compaction::SummaryProgress::default(),
            summary_started_at_ms: None,
            phase: None,
            last_event_at_ms: None,
            turn_started_at_ms: None,
            running_tools: Vec::new(),
            background_subagents: Vec::new(),
            background_processes: Vec::new(),
            loading_processes: false,
            processes_stale: false,
            activity_retry: None,
            activity_details_open_for: Vec::new(),
            streaming_message_id: None,
            streaming_thinking_len: 0,
            streaming_content_len: 0,
            branch: None,
            switch: None,
            stopping: false,
            at_bottom: true,
            unseen: false,
            running: false,
        }
    }
}

impl Chat {
    pub(super) fn rebuild(
        &mut self,
        session_id: &str,
        bots: &[Bot],
        outbox: &Outbox,
        store: &Store,
    ) {
        self.running = is_running(session_id, bots, outbox, store);
        let mut delivery = HashMap::new();
        let mut waiting = Vec::new();
        let mut pending = 0;
        let held = self.transcript.messages.len();
        for m in outbox.of(session_id) {
            if self.transcript.contains(&m.id) {
                continue;
            }
            let state = match &m.state {
                SendState::Sending => Delivery::Sending,
                SendState::Held => Delivery::Held,
                SendState::Steering => Delivery::Waiting {
                    can_force: false,
                    forcing: false,
                    held: false,
                },
                SendState::Queued => Delivery::Queued,
                SendState::Failed(why) => Delivery::Failed(why.clone()),
            };
            delivery.insert(m.id.clone(), state);
            if m.steer || matches!(m.state, SendState::Queued | SendState::Steering) {
                waiting.push(m.message());
            } else {
                self.transcript.messages.push(m.message());
                pending += 1;
            }
        }
        for entry in &self.waiting {
            if self.transcript.contains(&entry.id) {
                continue;
            }
            let failed = matches!(delivery.get(&entry.id), Some(Delivery::Failed(_)));
            if !failed {
                delivery.insert(
                    entry.id.clone(),
                    Delivery::Waiting {
                        can_force: entry.can_force,
                        forcing: entry.forcing,
                        held: entry.held(),
                    },
                );
            }
            if !waiting.iter().any(|m| m.id == entry.id) {
                waiting.push(Outgoing::waiting_message(entry));
            }
        }
        let context = rows::Context {
            bots,
            session_id,
            running: self.running,
            open: &self.open_turns,
            access: &self.access,
            delivery: &delivery,
            waiting: &waiting,
        };
        self.rows = rows::rows(&self.transcript.messages, &context, time::day_key);
        debug_assert_eq!(self.transcript.messages.len(), held + pending);
        self.transcript.messages.truncate(held);
        self.revision += 1;
    }
}

/// A turn is under way: the daemon says so, or a message that starts one is on its way.
/// The bots list speaks for a bot's own chat, the overview for a session a bot manages.
pub(super) fn is_running(session_id: &str, bots: &[Bot], outbox: &Outbox, store: &Store) -> bool {
    let daemon = match bots.iter().find(|b| b.session_id == session_id) {
        Some(bot) => bot.running(),
        None => store.session(session_id).is_some_and(|s| s.running()),
    };
    daemon
        || outbox
            .of(session_id)
            .any(|m| !m.steer && m.state == SendState::Sending)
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
    pub sidebar: sidebar::SidebarUi,
    /// By session id.
    pub chats: HashMap<String, Chat>,
    /// Rows the person opened.
    pub expanded: HashSet<String>,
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
            sidebar: sidebar::SidebarUi::default(),
            chats: HashMap::new(),
            expanded: HashSet::new(),
            draft: TextEdit::default(),
            composer_focused: false,
            drafts: HashMap::new(),
            outbox: Outbox::default(),
            online: false,
            lost: false,
            link: None,
            marks_read: false,
            clock_tick: 0,
            next_clock_at: None,
            focused: false,
            persists: false,
            source_name,
            dark: None,
            requests,
        }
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
        self.ask(Request::BotOrder);
        self.ask(Request::Models);
    }

    pub fn restore(&mut self, saved: Saved) {
        self.drafts = saved.drafts.into_iter().collect();
        self.outbox.items = saved.outbox;
    }

    pub(super) fn save(&self) {
        if !self.persists {
            return;
        }
        let mut saved = Saved {
            drafts: self.drafts.clone().into_iter().collect(),
            outbox: self.outbox.items.clone(),
        };
        if let Some(session_id) = self.own_session_id() {
            saved.drafts.insert(session_id, self.draft.text.clone());
        }
        saved.drafts.retain(|_, text| !text.is_empty());
        self.ask(Request::Save(saved));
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

    /// Applies a `UiState` document if its revision is at least as new as ours (or strictly newer
    /// when `require_newer` is set, to ignore our own echo).
    pub(super) fn apply_ui_state_doc(&mut self, doc: UiState, require_newer: bool) -> bool {
        if require_newer && doc.revision <= self.ui_state_revision {
            return false;
        }
        if !require_newer && doc.revision < self.ui_state_revision {
            return false;
        }
        self.ui_state_revision = doc.revision;
        self.bot_order = doc.bot_order.clone();
        self.sidebar.store.ui_state = doc;
        self.sidebar.store.ui_state_loaded = true;
        self.sidebar.store.ui_state_error = None;
        self.sidebar.seed_collapsed();
        self.sort_bots();
        true
    }

    /// Puts the bots in the daemon's order, then the person's (with pending moves replayed).
    pub(in crate::ui) fn sort_bots(&mut self) {
        self.bots
            .sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        let order = self.displayed_bot_order();
        self.bots = sort_by_order(&self.bots, &order, |b| b.id.as_str());
    }

    /// Whether any visible elapsed clock needs the shared 1-second timer right now.
    pub fn has_running_clock(&self) -> bool {
        if let Some(bot) = self.bot() {
            if bot.compacting || bot.summarizing || bot.running() {
                return true;
            }
            if self
                .chats
                .get(&bot.session_id)
                .is_some_and(|c| !c.background_processes.is_empty())
            {
                return true;
            }
        }
        self.overview
            .compaction_live
            .as_ref()
            .is_some_and(|ses| ses.live.as_ref().is_some_and(|l| l.active))
    }

    /// Merges compaction/migration elapsed start time, stage, and words from `GET /api/bots`:
    /// never fewer words, never an earlier stage, and keeps the known start time unless it
    /// differs by more than 2 seconds.
    pub(super) fn hydrate_summary_progress(&mut self) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        for bot in &self.bots {
            if !bot.compacting && !bot.summarizing {
                continue;
            }
            if let Some(snap) = &bot.summary_progress {
                let chat = self.chats.entry(bot.session_id.clone()).or_default();
                chat.summary_progress.merge_snapshot(snap);
                chat.summary_words = chat.summary_progress.words;
                let elapsed_ms = if bot.compacting {
                    snap.compaction_ms
                } else {
                    snap.migration_ms
                };
                if let Some(ms) = elapsed_ms {
                    let candidate = now_ms - ms.max(0);
                    match chat.summary_started_at_ms {
                        Some(existing) if (existing - candidate).abs() <= 2_000 => {}
                        _ => chat.summary_started_at_ms = Some(candidate),
                    }
                }
            }
        }
    }

    pub fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::Bots(Ok(bots)) => {
                self.bots = bots;
                self.hydrate_summary_progress();
                self.sort_bots();
                self.forget_gone_bot_menu();
                self.bots_loaded = true;
                self.bots_error = None;
                self.preferences.sync_from_bots(&self.bots);
                self.settle_running();
                self.send_queued();
            }
            Reply::Bots(Err(error)) => self.bots_error = Some(error),
            Reply::BotOrder(order) => {
                if let Ok(doc) = order {
                    self.apply_ui_state_doc(doc, false);
                }
            }
            Reply::BotOrderSaved { batch_len, result } => {
                self.saving_order = false;
                match result {
                    Ok(saved) => {
                        self.apply_ui_state_doc(saved, false);
                        let drop_n = batch_len.min(self.pending_moves.len());
                        self.pending_moves.drain(..drop_n);
                        self.order_error = None;
                        self.sort_bots();
                        self.flush_bot_order();
                    }
                    Err(err) => {
                        self.pending_moves.clear();
                        self.sort_bots();
                        let reason = if err.is_empty() {
                            "unknown error"
                        } else {
                            err.as_str()
                        };
                        let msg = format!("Could not save the bot order: {reason}");
                        self.order_error = Some(msg.clone());
                        self.show_toast(msg, super::kit::ToastTone::Error);
                    }
                }
            }
            Reply::Permissions { model, result } => self.permissions_read(&model, result),
            Reply::BotForked { bot_id, result } => self.bot_forked(&bot_id, result.map(|b| *b)),
            Reply::Models(models) => {
                if let Ok(models) = models {
                    self.choices = picker::deduplicate(&models);
                    self.models = models;
                }
            }
            Reply::Favorites(list) => self.favorites = list.ok().or(self.favorites.take()),
            Reply::Engines(list) => {
                if let Ok(list) = list {
                    self.engines = list;
                }
            }
            Reply::FavoritesSet { previous, result } => self.favorites_saved(previous, result),
            Reply::ModelSet {
                session_id,
                previous,
                strategy,
                result,
            } => self.model_set(&session_id, previous, strategy, result),
            Reply::Preview {
                session_id,
                message_id,
                preview,
            } => self.previewed(&session_id, &message_id, preview),
            Reply::Branch { session_id, branch } => {
                if let (Some(chat), Ok(branch)) = (self.chats.get_mut(&session_id), branch) {
                    chat.branch = branch;
                }
            }
            Reply::Access {
                session_id,
                requests,
            } => {
                if let (Some(chat), Ok(requests)) = (self.chats.get_mut(&session_id), requests) {
                    chat.access = requests;
                    self.rebuild(&session_id);
                }
            }
            Reply::Processes {
                session_id,
                processes,
            } => {
                let refetch = if let Some(chat) = self.chats.get_mut(&session_id) {
                    chat.loading_processes = false;
                    if chat.processes_stale {
                        chat.processes_stale = false;
                        true
                    } else {
                        if let Ok(list) = processes {
                            chat.background_processes = list
                                .into_iter()
                                .filter(|p| p.status == "running")
                                .map(|p| {
                                    let started_at_ms =
                                        chrono::DateTime::parse_from_rfc3339(&p.started_at)
                                            .ok()
                                            .map(|dt| dt.timestamp_millis());
                                    crate::model::activity::BackgroundProcess {
                                        id: p.id,
                                        command: p.command,
                                        started_at_ms,
                                    }
                                })
                                .collect();
                        }
                        false
                    }
                } else {
                    false
                };
                if refetch {
                    self.load_processes(&session_id);
                }
            }
            Reply::Messages {
                session_id,
                before,
                page,
            } => self.page(session_id, before, page),
        }
    }

    fn page(&mut self, session_id: String, before: Option<String>, page: Result<Page, String>) {
        let running = self.running(&session_id);
        let own = self.bots.iter().any(|b| b.session_id == session_id);
        let Some(chat) = self.chats.get_mut(&session_id) else {
            return;
        };
        chat.loading = false;
        let stale = std::mem::take(&mut chat.stale);
        match page {
            // A failed re-read leaves what is shown; the offline note says why.
            Err(error) if before.is_none() && chat.loaded => {
                // A managed session can be gone while the daemon is fine.
                if own {
                    self.bots_error = Some(error);
                }
                return;
            }
            Err(error) => chat.error = Some(error),
            Ok(page) => {
                if before.is_some() {
                    chat.transcript.prepend_older(page);
                } else {
                    let had_live = !chat.transcript.messages.is_empty();
                    if chat.loaded || had_live {
                        if !chat.loaded {
                            chat.transcript.has_more = page.has_more;
                        }
                        chat.transcript.refresh(page, running);
                    } else {
                        chat.transcript = Transcript::from_page(page);
                    }
                    chat.loaded = true;
                    if running {
                        chat.running_tools = crate::model::activity::running_tools_from_messages(
                            &chat.transcript.messages,
                            &chat.running_tools,
                        );
                    } else {
                        chat.running_tools.clear();
                        chat.activity_details_open_for.clear();
                    }
                }
                // Whatever the chat now holds was stored: it needs no confirmation.
                let stored = &chat.transcript;
                let before_len = self.outbox.items.len();
                self.outbox
                    .items
                    .retain(|m| m.session_id != session_id || !stored.contains(&m.id));
                if before_len != self.outbox.items.len() {
                    self.save();
                }
                self.rebuild(&session_id);
            }
        }
        if stale {
            self.reload(&session_id);
        }
    }
}
