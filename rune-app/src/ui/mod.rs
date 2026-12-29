//! The view: app state, what it asks the loader for, and the window's layout.

mod chat;
mod composer;
pub mod gallery;
pub mod kit;
mod live;
pub mod overview;
mod send;
mod sidebar;
mod state;
pub mod time;
mod transcript;

use std::rc::Rc;

use rune::{Align, Color, Cx, El, Transition, col, el, row, text};

use crate::model::types::Bot;

pub use kit::Theme;
pub use state::{Attention, Chat, Reply, Request, State};

/// Below this window width the list and the chat take turns.
pub const NARROW: f32 = 700.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.env().system_dark);
    let theme = Rc::new(Theme::new(dark));
    let (width, _) = cx.window_size();
    let narrow = width < NARROW;
    let root = col()
        .w_full()
        .h_full()
        .fill(theme.canvas)
        .on_window_focus(|s: &mut State, focused, _| s.set_focused(focused));

    if !s.bots_loaded {
        return root.child(match &s.bots_error {
            Some(error) => unreachable(&theme, &s.source_name, error),
            None => kit::centered_note(&theme, "Connecting to mahcode…", ""),
        });
    }
    let place = overview::place(width, narrow);
    let body = if narrow {
        match s.bot() {
            Some(bot) if s.overview.open_in(place) => overview::panel(s, bot, &theme, place),
            None if s.managed.is_none() => sidebar::view(s, &theme, true),
            bot => main_pane(s, bot, &theme, true, place),
        }
    } else {
        let bot = s.bot();
        let main = if bot.is_some() || s.managed.is_some() {
            main_pane(s, bot, &theme, false, place)
        } else {
            kit::centered_note(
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
            )
        };
        let mut centre = row()
            .key("main")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .child(col().grow(1.0).min_w(0.0).h_full().child(main));
        if let Some(bot) = s.bot()
            && s.overview.open_in(place)
        {
            let panel = overview::panel(s, bot, &theme, place);
            centre = centre.child(match place {
                overview::Place::Over => over_chat(&theme, panel),
                _ => panel,
            });
        }
        row()
            .w_full()
            .h_full()
            .child(sidebar::view(s, &theme, false))
            .child(centre)
    };
    root.child(body).children(overview::dialogs(s, &theme))
}

/// The bot's chat, with an open session in front of it; a session can also be open with no bot.
/// The chat stays laid out underneath, out of reach, so it is where it was left on the way back.
fn main_pane(
    s: &State,
    bot: Option<&Bot>,
    theme: &Rc<Theme>,
    narrow: bool,
    place: overview::Place,
) -> El {
    let chat = bot.map(|bot| chat::view(s, bot, theme, narrow, place).key("bot-chat"));
    let mut pane = col().w_full().h_full().min_h(0.0);
    let Some(id) = &s.managed else {
        return pane.children(chat);
    };
    let session = overview::session_view::view(s, bot, id, theme, narrow, place)
        .w_full()
        .h_full()
        .fill(theme.canvas);
    match chat {
        Some(chat) => {
            pane = pane.child(chat.inert());
            pane.child(session.absolute(0.0, 0.0))
        }
        None => pane.child(session),
    }
}

/// The panel over the chat's right edge; a press beside it closes it.
fn over_chat(theme: &Theme, panel: El) -> El {
    let shade = Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.5 } else { 0.25 });
    row()
        .key("overview-over")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .fill(shade)
        .transition(Transition::opacity())
        .child(
            panel
                .shadow(0.0, 32.0, Color::srgb_u8(0, 0, 0).alpha(0.3))
                .modal(true, |s: &mut State| {
                    s.overview.set_open(overview::Place::Over, false);
                }),
        )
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
