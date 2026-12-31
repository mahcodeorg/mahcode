//! The bot overview beside a chat: what of it the app holds, and where it stands in the window.

mod actions;
pub(crate) use actions::quota_want_for_model;
pub mod compaction;
pub mod compaction_card;
pub mod compaction_live;
mod compaction_live_tab;
pub mod compaction_reading;
pub mod compaction_state;
pub mod context_history;
pub mod context_items;
pub mod context_state;
pub mod context_view;
mod dialogs;
pub(crate) mod lists;
mod panel;
pub(crate) mod processes;
mod sections;
pub mod session_view;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};

use rune::TextEdit;

pub use dialogs::view as dialogs;
pub use panel::view as panel;
pub use sections::context_bar_color;

use super::State;
use crate::model::context::{ContextCommand, StampedContextCommand};
use crate::model::overview::api;
use crate::model::overview::store::Store;
use crate::model::overview::worker::{Command, Message};
use crate::model::source::Source;

/// The panel's width when it floats beside or over the chat.
pub const WIDTH: f32 = 340.0;
/// Space around the floating card.
pub const MARGIN: f32 = 16.0;
/// Room the chat leaves on its right for the floating card.
pub const INSET: f32 = WIDTH + 2.0 * MARGIN;
/// The card floats beside the chat when the column holds the 768 px transcript, the card's 264 px
/// and three 16 px gaps (`overviewMode` in `session/overviewModel.ts`); in less room it lies
/// over the chat, and the web app's button opens it as a popover.
pub const FLOAT_MIN_COLUMN: f32 = 768.0 + 264.0 + 3.0 * 16.0;

/// How the panel stands in a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A card floating beside the chat.
    Beside,
    /// Over the chat's right edge.
    Over,
    /// The whole window, on a phone.
    Page,
}

/// Where the panel stands in a window: the column is what the chat has, once the rail and the
/// sidebar (when it is shown) have their share.
pub fn place_in_window(width: f32, narrow: bool, sidebar_shown: bool) -> Place {
    place_in_window_with_sidebar(width, narrow, sidebar_shown, super::sidebar::WIDTH)
}

pub fn place_in_window_with_sidebar(
    width: f32,
    narrow: bool,
    sidebar_shown: bool,
    sidebar_width: f32,
) -> Place {
    let rail = if narrow {
        0.0
    } else {
        super::frame::rail::WIDTH
    };
    let sidebar = if sidebar_shown && !narrow {
        sidebar_width
    } else {
        0.0
    };
    place(width - rail - sidebar, narrow)
}

/// Where the panel stands beside a chat column `width` wide.
pub fn place(width: f32, narrow: bool) -> Place {
    if narrow {
        Place::Page
    } else if width >= FLOAT_MIN_COLUMN {
        Place::Beside
    } else {
        Place::Over
    }
}

/// A delete waiting for its answer.
pub struct Deleting {
    pub session_id: String,
    pub title: String,
    pub busy: bool,
    pub error: Option<String>,
}

/// What the open overview is watching: a bot's panel or a session's card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Watching {
    Bot(String),
    Session(String),
}

pub struct Overview {
    pub store: Store,
    commands: Option<Sender<Command>>,
    /// Whether the panel beside the chat is open.
    beside_open: bool,
    /// Whether the panel over the chat is open.
    over_open: bool,
    /// Phone bottom sheet state (`Place::Page`).
    pub sheet: crate::ui::kit::sheet::SheetState,
    /// Folded sections; every section starts open.
    folded: HashSet<&'static str>,
    /// Every MCP server is listed, not only the first few.
    pub mcp_all: bool,
    /// Every background process is listed, not only the first 5.
    pub processes_all: bool,
    /// The MCP server whose detail is shown.
    pub mcp_open: Option<String>,
    /// The full list of managed sessions.
    pub list_open: bool,
    pub query: TextEdit,
    pub deleting: Option<Deleting>,
    pub stopping: HashSet<String>,
    pub compacting: HashSet<String>,
    pub checking_mail: HashSet<String>,
    /// What the last action of a bot said, and whether it failed.
    pub said: Option<(String, String, bool)>,
    /// The bot or session the open overview is about.
    watching: Option<Watching>,
    /// Sessions whose MCP servers are to be discovered once the remembered list arrives.
    discover: HashSet<String>,
    /// Open Live compaction inspection dialog, created fresh on open and dropped on close.
    pub compaction_live: Option<compaction_state::CompactionLiveSession>,
    /// Remembers per-session if compaction was running so `slide_in` can animate out cleanly.
    pub compaction_was_running: HashSet<String>,
    /// Last compaction card content per session so `slide_in` keeps it while closing.
    pub compaction_last: HashMap<String, compaction_card::LastCompaction>,
    /// When a closed compaction card finishes `slide_in` and its slot/cache are removed.
    pub compaction_hide_at: HashMap<String, f64>,
    /// Whether the pointer hovers over the overview compaction card (shifts arrow +2 px).
    pub compaction_card_hovered: bool,
    /// Whether the pointer hovers over the overview schedules row (shows the chevron).
    pub schedules_hovered: bool,
    /// Whether the pointer hovers over the Claude usage link in the quota section.
    pub quota_link_hovered: bool,
    /// Element key that opened the live compaction dialog so Escape returns focus there.
    pub compaction_opener: Option<String>,
    /// Open Bot Context modal, created fresh on open and dropped on close.
    pub context_session: Option<context_state::BotContextSession>,
    /// Overview card state for a running, completed, or failed Bot Context update.
    pub update_card: context_state::UpdateCardState,
    /// Stamped worker channel for live compaction & Bot Context HTTP requests.
    context_commands: Option<Sender<StampedContextCommand>>,
    context_generation: u64,
}

impl Default for Overview {
    fn default() -> Overview {
        Overview {
            store: Store::default(),
            commands: None,
            beside_open: true,
            over_open: false,
            sheet: crate::ui::kit::sheet::SheetState::new(0x7368_6565_7431_u64),
            folded: HashSet::from(["processes", "session-mcp"]),
            mcp_all: false,
            processes_all: false,
            mcp_open: None,
            list_open: false,
            query: TextEdit::default(),
            deleting: None,
            stopping: HashSet::new(),
            compacting: HashSet::new(),
            checking_mail: HashSet::new(),
            said: None,
            watching: None,
            discover: HashSet::new(),
            compaction_live: None,
            compaction_was_running: HashSet::new(),
            compaction_last: HashMap::new(),
            compaction_hide_at: HashMap::new(),
            compaction_card_hovered: false,
            schedules_hovered: false,
            quota_link_hovered: false,
            compaction_opener: None,
            context_session: None,
            update_card: context_state::UpdateCardState::default(),
            context_commands: None,
            context_generation: 0,
        }
    }
}

/// Answers everything the panel has asked so far on this thread: for fixtures and tests.
pub fn serve_pending(state: &mut State, commands: &Receiver<Command>, source: &Source) {
    while let Ok(command) = commands.try_recv() {
        match command {
            Command::Fetch(want) => {
                let result = api::fetch(source, &want);
                state.apply_overview(Message::Fetched(want, result));
            }
            Command::Act(act) => {
                let result = api::run(source, &act);
                state.apply_overview(Message::Done(act, result));
            }
            Command::Watch(_) => {}
        }
    }
}

impl Overview {
    /// Where reads and actions are sent; without it the panel asks for nothing.
    pub fn connect(&mut self, commands: Sender<Command>) {
        self.commands = Some(commands);
    }

    pub(crate) fn connected(&self) -> bool {
        self.commands.is_some()
    }

    /// Connects the stamped worker used for Bot Context and Live Compaction requests.
    pub fn connect_context(&mut self, commands: Sender<StampedContextCommand>) {
        self.context_commands = Some(commands);
    }

    pub(crate) fn next_context_gen(&mut self) -> u64 {
        self.context_generation = self.context_generation.wrapping_add(1);
        self.context_generation
    }

    pub(crate) fn send_context(&self, generation: u64, command: ContextCommand) {
        if let Some(tx) = &self.context_commands {
            let _ = tx.send(StampedContextCommand {
                generation,
                command,
            });
        }
    }

    fn send(&self, command: Command) {
        // The worker outlives the window; a failed send only happens while quitting.
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }

    /// The bot whose overview is open, when one is.
    pub fn watching_bot(&self) -> Option<String> {
        match &self.watching {
            Some(Watching::Bot(id)) => Some(id.clone()),
            _ => None,
        }
    }

    /// What the open overview is watching, whether a bot or a session.
    pub fn watching(&self) -> Option<&Watching> {
        self.watching.as_ref()
    }

    pub fn open_in(&self, place: Place) -> bool {
        match place {
            Place::Beside => self.beside_open,
            Place::Over => self.over_open,
            Place::Page => self.sheet.is_open(),
        }
    }

    /// Room the chat leaves on its right for the floating card.
    pub fn inset(&self, place: Place) -> f32 {
        if place == Place::Beside && self.open_in(place) {
            INSET
        } else {
            0.0
        }
    }

    pub fn set_open(&mut self, place: Place, open: bool) {
        match place {
            Place::Beside => self.beside_open = open,
            Place::Over => self.over_open = open,
            Place::Page => self.sheet.set_open(open),
        }
    }

    pub fn is_open(&self, section: &str) -> bool {
        !self.folded.contains(section)
    }

    pub fn fold(&mut self, section: &'static str) {
        if !self.folded.remove(section) {
            self.folded.insert(section);
        }
    }
}
