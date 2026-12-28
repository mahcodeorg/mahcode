//! The view: app state, what it asks the loader for, and the window's layout.

mod chat;
mod composer;
pub mod gallery;
pub mod kit;
mod sidebar;
pub mod time;
mod transcript;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::Sender;

use rune::{Align, Color, Cx, El, TextEdit, col, el, row, text};

use crate::model::rows::{self, Row};
use crate::model::transcript::Transcript;
use crate::model::types::{AccessRequest, Bot, Page};

pub use kit::Theme;

/// Below this window width the list and the chat take turns.
pub const NARROW: f32 = 700.0;

/// Something to read, off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Bots,
    /// A personal bot's folder requests.
    Access {
        bot_id: String,
        session_id: String,
    },
    Messages {
        session_id: String,
        before: Option<String>,
    },
}

/// What came back.
#[derive(Debug)]
pub enum Reply {
    Bots(Result<Vec<Bot>, String>),
    Access {
        session_id: String,
        requests: Result<Vec<AccessRequest>, String>,
    },
    Messages {
        session_id: String,
        before: Option<String>,
        page: Result<Page, String>,
    },
}

/// One bot's chat as far as it is loaded.
#[derive(Default)]
pub struct Chat {
    pub transcript: Transcript,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// Bumped whenever rows are inserted or replaced, so the list rereads their keys.
    pub revision: u64,
    /// Turns the person opened.
    pub open_turns: HashSet<String>,
    pub access: Vec<AccessRequest>,
    /// The daemon was working on the last turn when the rows were built.
    running: bool,
}

impl Chat {
    fn rebuild(&mut self, session_id: &str, bots: &[Bot]) {
        self.running = bots
            .iter()
            .any(|b| b.session_id == session_id && b.running());
        let context = rows::Context {
            bots,
            session_id,
            running: self.running,
            open: &self.open_turns,
            access: &self.access,
        };
        self.rows = rows::rows(&self.transcript.messages, &context, time::day_key);
        self.revision += 1;
    }
}

pub struct State {
    pub bots: Vec<Bot>,
    pub bots_loaded: bool,
    pub bots_error: Option<String>,
    /// The selected bot's id.
    pub selected: Option<String>,
    /// By session id.
    pub chats: HashMap<String, Chat>,
    /// Rows the person opened.
    pub expanded: HashSet<String>,
    pub draft: TextEdit,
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
            selected: None,
            chats: HashMap::new(),
            expanded: HashSet::new(),
            draft: TextEdit::default(),
            source_name,
            dark: None,
            requests,
        }
    }

    fn ask(&self, request: Request) {
        // The loader outlives the window; a failed send only happens while quitting.
        let _ = self.requests.send(request);
    }

    pub fn bot(&self) -> Option<&Bot> {
        let id = self.selected.as_deref()?;
        self.bots.iter().find(|b| b.id == id)
    }

    pub fn chat(&self) -> Option<&Chat> {
        self.chats.get(&self.bot()?.session_id)
    }

    pub fn retry(&mut self) {
        self.bots_error = None;
        self.ask(Request::Bots);
    }

    /// Opens a bot's chat and reads its latest page; an already loaded chat shows meanwhile.
    pub fn select(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let (session_id, private) = (bot.session_id.clone(), bot.private);
        let opened = self.selected.as_deref() != Some(bot_id);
        if opened {
            self.selected = Some(bot_id.to_owned());
            self.draft = TextEdit::default();
        }
        // A private chat is never asked for.
        if private {
            return;
        }
        if opened && self.bot().is_some_and(Bot::personal) {
            self.ask(Request::Access {
                bot_id: bot_id.to_owned(),
                session_id: session_id.clone(),
            });
        }
        let chat = self.chats.entry(session_id.clone()).or_default();
        if !chat.loading && (opened || !chat.loaded || chat.error.is_some()) {
            chat.loading = true;
            chat.error = None;
            self.ask(Request::Messages {
                session_id,
                before: None,
            });
        }
    }

    /// Back to the list, in the one-column layout.
    pub fn deselect(&mut self) {
        self.selected = None;
    }

    /// Asks for the page before the oldest loaded message, once at a time.
    pub fn load_older(&mut self) -> bool {
        let Some(session_id) = self.bot().map(|b| b.session_id.clone()) else {
            return false;
        };
        let Some(chat) = self.chats.get_mut(&session_id) else {
            return false;
        };
        if chat.loading || !chat.loaded || chat.error.is_some() || !chat.transcript.has_more {
            return false;
        }
        let before = chat.transcript.oldest_id().map(str::to_owned);
        chat.loading = true;
        self.ask(Request::Messages { session_id, before });
        true
    }

    /// Retries an older page that failed.
    pub fn retry_older(&mut self) {
        if let Some(chat) = self
            .bot()
            .map(|b| b.session_id.clone())
            .and_then(|id| self.chats.get_mut(&id))
        {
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
        }
    }

    /// Opens or folds a turn's steps.
    pub fn toggle_turn(&mut self, fold: &str) {
        let Some(session_id) = self.bot().map(|b| b.session_id.clone()) else {
            return;
        };
        if let Some(chat) = self.chats.get_mut(&session_id) {
            if !chat.open_turns.remove(fold) {
                chat.open_turns.insert(fold.to_owned());
            }
            chat.rebuild(&session_id, &self.bots);
        }
    }

    pub fn toggle(&mut self, key: &str) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
    }

    pub fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::Bots(Ok(bots)) => {
                self.bots = bots;
                self.bots_loaded = true;
                self.bots_error = None;
                // A turn that started or ended changes what its rows show.
                for (session_id, chat) in &mut self.chats {
                    let running = self
                        .bots
                        .iter()
                        .any(|b| &b.session_id == session_id && b.running());
                    if chat.loaded && chat.running != running {
                        chat.rebuild(session_id, &self.bots);
                    }
                }
            }
            Reply::Access {
                session_id,
                requests,
            } => {
                if let (Some(chat), Ok(requests)) = (self.chats.get_mut(&session_id), requests) {
                    chat.access = requests;
                    chat.rebuild(&session_id, &self.bots);
                }
            }
            Reply::Bots(Err(error)) => self.bots_error = Some(error),
            Reply::Messages {
                session_id,
                before,
                page,
            } => {
                let Some(chat) = self.chats.get_mut(&session_id) else {
                    return;
                };
                chat.loading = false;
                match page {
                    // A failed re-read leaves what is shown; reopening the chat tries again.
                    Err(_) if before.is_none() && chat.loaded => {}
                    Err(error) => chat.error = Some(error),
                    Ok(page) => {
                        if before.is_some() {
                            chat.transcript.prepend_older(page);
                        } else if chat.loaded {
                            chat.transcript.refresh(page);
                        } else {
                            chat.transcript = Transcript::from_page(page);
                            chat.loaded = true;
                        }
                        chat.rebuild(&session_id, &self.bots);
                    }
                }
            }
        }
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.env().system_dark);
    let theme = Rc::new(Theme::new(dark));
    let (width, _) = cx.window_size();
    let narrow = width < NARROW;
    let root = col().w_full().h_full().fill(theme.canvas);

    if !s.bots_loaded {
        return root.child(match &s.bots_error {
            Some(error) => unreachable(&theme, &s.source_name, error),
            None => kit::centered_note(&theme, "Connecting to mahcode…", ""),
        });
    }
    let body = if narrow {
        match s.bot() {
            Some(bot) => chat::view(s, bot, &theme, true),
            None => sidebar::view(s, &theme, true),
        }
    } else {
        let main = match s.bot() {
            Some(bot) => chat::view(s, bot, &theme, false),
            None => kit::centered_note(
                &theme,
                if s.bots.is_empty() {
                    "No bots yet"
                } else {
                    "Pick a bot"
                },
                if s.bots.is_empty() {
                    "Create one in the mahcode web app and it shows up here."
                } else {
                    "Its chat opens here."
                },
            ),
        };
        row()
            .w_full()
            .h_full()
            .child(sidebar::view(s, &theme, false))
            .child(col().grow(1.0).min_w(0.0).h_full().child(main))
    };
    root.child(body)
}

/// The daemon did not answer; the loader keeps trying.
fn unreachable(theme: &Theme, source: &str, error: &str) -> El {
    let line = |s: String, size: f32, color: Color| {
        text(s)
            .font(theme.text(size, 400.0))
            .color(color)
            .wrap()
            .w_full()
            .max_w(440.0)
            .align(Align::Center)
    };
    col()
        .key("unreachable")
        .w_full()
        .h_full()
        .center()
        .gap(kit::space::M)
        .padding(kit::space::XL)
        .child(kit::dot(theme.danger, 10.0))
        .child(
            text("Cannot reach mahcode")
                .font(theme.text(kit::size::TITLE, 600.0))
                .color(theme.fg),
        )
        .child(line(
            format!("Nothing answered at {source}. Trying again every few seconds."),
            kit::size::CARD,
            theme.muted,
        ))
        .child(line(error.to_owned(), kit::size::SMALL, theme.faint))
        .child(el().h(kit::space::XS))
        .child(kit::button(theme, "retry", "Try now", State::retry))
}
