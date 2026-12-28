//! The view: app state, what it asks the loader for, and the window's layout.

mod chat;
mod composer;
pub mod gallery;
pub mod kit;
mod live;
mod send;
mod sidebar;
mod state;
pub mod time;
mod transcript;

use std::rc::Rc;

use rune::{Align, Color, Cx, El, col, el, row, text};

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
