//! The phone's bar for an open chat or session, filled from the app's state.

use rune::{El, el};

use super::phone_header::{self, Bar, Identity, Lead, Phase};
use crate::model::types::Bot;
use crate::ui::kit::{Theme, avatar, icons};
use crate::ui::{State, overview, sidebar, telemetry};

fn elapsed(s: &State, session_id: &str, phase: Phase) -> Option<String> {
    let chat = s.chats.get(session_id)?;
    let since = match phase {
        Phase::Working => chat.turn_started_at_ms,
        Phase::Compacting => chat.summary_started_at_ms.or(chat.turn_started_at_ms),
        _ => None,
    }?;
    let now = chrono::Utc::now().timestamp_millis();
    Some(crate::model::processes::format_duration(
        (now - since).max(0),
    ))
}

/// The dot on the overview button while the bot works (`SessionOverview.tsx`).
pub fn busy_dot(theme: &Theme) -> El {
    el().key("overview-busy-dot")
        .size(8.0, 8.0)
        .radius(4.0)
        .fill(theme.working)
        .border(2.0, theme.panel)
        .pin(Some(24.0), Some(8.0), None, None)
}

/// Opens and closes the bot's overview, a finger wide.
pub fn overview_button(s: &State, theme: &Theme, place: overview::Place, busy: bool) -> El {
    let shown = s.overview.open_in(place);
    let button = phone_header::touch_button(
        theme,
        "overview-toggle",
        &icons::LAYOUT_LIST,
        if shown {
            "Hide bot overview"
        } else {
            "Show bot overview"
        },
        move |s: &mut State| {
            let open = !s.overview.open_in(place);
            s.set_overview_open(place, open);
        },
    )
    .checked(shown);
    if busy {
        button.child(busy_dot(theme))
    } else {
        button
    }
}

/// A bot's own chat.
pub fn bot(s: &State, bot: &Bot, theme: &Theme, place: overview::Place) -> El {
    let compacting = bot.compacting || bot.summarizing;
    let phase = Phase::of(compacting, bot.attention.is_some(), bot.running());
    let picture = avatar::view(sidebar::face(bot), 36.0, theme);
    let picture = if compacting {
        avatar::ring(
            theme,
            avatar::Ring::Compacting,
            "chat-avatar-ring",
            (36.0_f32 * 0.28).round(),
            picture,
        )
    } else {
        picture
    };
    phone_header::view(
        theme,
        Bar {
            lead: Lead::Menu,
            title: &bot.name,
            identity: Some(Identity {
                picture: Some(picture),
                phase,
                elapsed: elapsed(s, &bot.session_id, phase),
            }),
            trailing: vec![
                overview_button(s, theme, place, bot.running() || compacting),
                telemetry::chip(s, theme, &bot.session_id, true),
            ],
        },
    )
}

/// What a session shows about itself.
pub struct Session<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub compacting: bool,
    pub asking: bool,
    pub running: bool,
}

/// A session open in the main area: back to its bot, or the menu when it has none.
pub fn session(
    s: &State,
    bot: Option<&Bot>,
    about: Session<'_>,
    theme: &Theme,
    place: overview::Place,
    mut actions: Vec<El>,
) -> El {
    let phase = Phase::of(about.compacting, about.asking, about.running);
    let lead = match bot {
        Some(bot) => Lead::Back {
            label: format!("Back to {}", bot.name),
            on_press: State::close_managed,
        },
        None => Lead::Menu,
    };
    if bot.is_some() {
        actions.push(overview_button(
            s,
            theme,
            place,
            about.running || about.compacting,
        ));
    }
    actions.push(telemetry::chip(s, theme, about.id, true));
    phone_header::view(
        theme,
        Bar {
            lead,
            title: about.title,
            identity: Some(Identity {
                picture: None,
                phase,
                elapsed: elapsed(s, about.id, phase),
            }),
            trailing: actions,
        },
    )
}

/// Nothing is open yet: the menu button and the app's name.
pub fn empty(theme: &Theme, title: &str) -> El {
    phone_header::view(
        theme,
        Bar {
            lead: Lead::Menu,
            title,
            identity: None,
            trailing: Vec::new(),
        },
    )
}
