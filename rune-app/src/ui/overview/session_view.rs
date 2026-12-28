//! A managed session opened in the main area: its bar with the way back, and its transcript.

use std::rc::Rc;

use chrono::Utc;
use rune::{El, col, row};

use super::super::kit::{self, Look, Theme, Tone, icons, space};
use super::super::{State, chat};
use super::Place;
use crate::model::overview::text;
use crate::model::types::Bot;

pub fn view(s: &State, bot: &Bot, id: &str, theme: &Rc<Theme>, narrow: bool, place: Place) -> El {
    let session = s.overview.store.session(id);
    let title = session.map_or_else(|| "Session".to_owned(), |x| x.label());
    let subtitle = session.map(|x| {
        let models = s.overview.store.models().data.unwrap_or_default();
        let mut parts = vec![
            x.attention()
                .map_or_else(|| x.status.clone(), str::to_owned),
        ];
        parts.extend(
            x.selected_model
                .as_deref()
                .map(|m| text::model_name(m, models)),
        );
        parts.extend(text::parse_time(&x.updated_at).map(|at| text::ago(at, Utc::now())));
        parts.extend(x.workspace().map(str::to_owned));
        let color = if x.attention().is_some() {
            theme.shades(Tone::Warn).ink
        } else if x.running() {
            theme.working
        } else if x.status == "faulted" {
            theme.danger
        } else {
            theme.faint
        };
        (parts.join(" · "), color)
    });
    let back = kit::icon_button(
        theme,
        "session-back",
        &icons::BACK,
        &format!("Back to {}", bot.name),
        State::close_managed,
    )
    .help(format!("Back to {}", bot.name));
    let mut actions = Vec::new();
    if let Some(x) = session {
        let id = x.id.clone();
        if x.running() {
            let mut stop = kit::small_button(
                theme,
                "session-stop",
                Some(&icons::STOP),
                "Stop",
                Look::Quiet,
                move |s: &mut State| s.stop_session(&id),
            );
            if s.overview.stopping.contains(&x.id) {
                stop = stop.disabled(true).opacity(0.45);
            }
            actions.push(stop);
        } else {
            actions.push(kit::small_button(
                theme,
                "session-delete",
                Some(&icons::TRASH),
                "Delete",
                Look::Danger,
                move |s: &mut State| s.ask_delete(&id),
            ));
        }
    }
    actions.push(chat::panel_toggle(s, theme, place));
    let mut pane = col().w_full().h_full().min_h(0.0).child(
        kit::title_bar(theme, Some(back), &title, subtitle, actions)
            .key("session-head")
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline),
    );
    if let Some((about, words, true)) = &s.overview.said
        && about == id
    {
        pane = pane.child(row().w_full().px(space::M).pt(space::S).child(kit::error(
            theme,
            "session-failed",
            words,
            None::<fn(&mut State)>,
        )));
    }
    let private = session.is_some_and(|x| x.private);
    pane.child(
        col()
            .key("session-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(chat::body(
                s,
                chat::Target {
                    session_id: id,
                    private,
                    name: &title,
                },
                theme,
                narrow,
            )),
    )
    .child(
        row()
            .w_full()
            .justify_center()
            .py(space::S)
            .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
            .child(kit::meta_line(
                theme,
                &icons::BOT,
                &format!("Managed by {} · read only here", bot.name),
                theme.faint,
            )),
    )
}
