//! The main pane with nothing open (`layout/EmptyState.tsx`): "New session", and a first bot
//! while there are none.

use rune::{Align, El, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, icons, size, space};

/// The mahcode mark at the web's 60 px, still.
fn logo(theme: &Theme) -> El {
    row()
        .size(60.0, 60.0)
        .shrink_by(0.0)
        .radius(16.0)
        .center()
        .fill(theme.raised)
        .border(1.0, theme.border)
        .role("img")
        .label("mahcode")
        .child(icons::view(&icons::CHEVRON_RIGHT, 32.0, theme.accent))
        .child(el().size(9.0, 25.0).radius(2.0).fill(theme.warn))
}

fn words(theme: &Theme, what: &str, size: f32, weight: f32, color: rune::Color) -> El {
    text(what.to_owned())
        .font(theme.text(size, weight))
        .color(color)
        .wrap()
        .w_full()
        .max_w(384.0)
        .align(Align::Center)
}

impl State {
    /// The first bot goes into the first project listed; without one it is a personal bot.
    fn create_first_bot(&mut self) {
        let project = self.front_project().or_else(|| {
            let projects = &self.sidebar.store.projects;
            let shown = projects.iter().find(|p| p.hidden_at.is_none());
            shown.map(|p| p.id.clone())
        });
        match project {
            Some(id) => self.open_new_bot_dialog(&id),
            None => self.open_new_personal_bot_dialog(),
        }
    }
}

pub fn view(s: &State, theme: &Theme) -> El {
    let first_bot = s.bots_loaded && s.bots.is_empty();
    let mut buttons = row().w_full().flex_wrap().justify_center().gap(space::S);
    if first_bot {
        buttons = buttons.child(
            kit::small_button(
                theme,
                "empty-first-bot",
                Some(&icons::BOT),
                "Create your first bot",
                Look::Accent,
                |s: &mut State| s.create_first_bot(),
            )
            .h(36.0),
        );
    }
    buttons = buttons.child(
        kit::small_button(
            theme,
            "empty-new-session",
            Some(&icons::MESSAGES_SQUARE),
            "New session",
            if first_bot { Look::Quiet } else { Look::Accent },
            |s: &mut State| s.open_new_project(false),
        )
        .h(36.0),
    );
    col()
        .key("empty-pane")
        .w_full()
        .h_full()
        .min_h(0.0)
        .center()
        .px(space::L)
        .gap(space::L)
        .child(logo(theme))
        .child(words(
            theme,
            "What are we building?",
            size::BODY + 2.0,
            550.0,
            theme.fg,
        ))
        .child(words(
            theme,
            if first_bot {
                "Start with a bot: it looks after your work and remembers what you tell it."
            } else {
                "Pick a session from the list or start a new one in a project."
            },
            size::UI,
            400.0,
            theme.muted,
        ))
        .child(buttons)
}
