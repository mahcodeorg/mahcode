//! A worker or normal session opened in the main area: its bar, transcript, and composer.

use std::rc::Rc;

use chrono::Utc;
use rune::{El, col, row};

use super::super::kit::{self, Look, Theme, Tone, icons, space};
use super::super::{State, chat, composer};
use super::Place;
use crate::model::overview::text;
use crate::model::types::Bot;

pub fn view(
    s: &State,
    bot: Option<&Bot>,
    id: &str,
    theme: &Rc<Theme>,
    narrow: bool,
    place: Place,
    reduced_motion: bool,
) -> El {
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
    // Who runs it, and whether that is the bot this view sits on.
    let owner = session
        .and_then(|x| x.owner_session_id.as_deref())
        .and_then(|own| s.bots.iter().find(|b| b.session_id == own));
    let mine = bot.is_some_and(|bot| owner.is_some_and(|o| o.id == bot.id));
    let back = match bot {
        Some(bot) => Some((format!("Back to {}", bot.name), true)),
        None => narrow.then(|| ("Back to bots".to_owned(), false)),
    }
    .map(|(label, over_chat)| {
        kit::icon_button(
            theme,
            "session-back",
            &icons::BACK,
            &label,
            move |s: &mut State| {
                if over_chat {
                    s.close_managed();
                } else {
                    s.deselect();
                }
            },
        )
        .help(label.clone())
    });
    // Only the sessions of the bot in front can be stopped or deleted from here.
    let mut actions = Vec::new();
    if let Some(x) = session.filter(|_| mine) {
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
    if bot.is_some() {
        actions.push(chat::panel_toggle(s, theme, place));
    }
    let pane = chat::drop_target(col().w_full().h_full().min_h(0.0)).child(
        kit::title_bar(theme, back, &title, subtitle, actions)
            .key("session-head")
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline),
    );
    // Only a bot's session leaves room below the title bar for the floating overview card.
    let inset = if bot.is_some() {
        s.overview.inset(place)
    } else {
        0.0
    };
    let mut under = col()
        .key("session-under")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pr(inset);
    if let Some((about, words, true)) = &s.overview.said
        && about == id
    {
        under = under.child(row().w_full().px(space::M).pt(space::S).child(kit::error(
            theme,
            "session-failed",
            words,
            None::<fn(&mut State)>,
        )));
    }
    let private = session.is_some_and(|x| x.private);
    let is_child = session.is_some_and(|x| x.parent_session_id.is_some());
    let summarizing = session.is_some_and(|x| x.summarizing);
    let has_attention = session.is_some_and(|x| x.attention().is_some());
    under = under.child(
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
                reduced_motion,
            ))
            .children(chat::jump_to_bottom(s, id, theme)),
    );
    under = under.children(chat::session_notices(
        s,
        chat::NoticeTarget {
            session_id: id,
            name: &title,
            summarizing,
            has_attention,
        },
        theme,
        narrow,
        reduced_motion,
    ));
    if !private {
        if is_child {
            under = under.child(
                row()
                    .key("session-child-view-only")
                    .w_full()
                    .justify_center()
                    .py(space::S)
                    .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                    .child(kit::meta_line(
                        theme,
                        &icons::BOT,
                        "Subagent sessions are view-only. Send input from the parent session.",
                        theme.faint,
                    )),
            );
        } else {
            under = under.child(
                composer::view(
                    s,
                    composer::Target::from_session(id, session, &title),
                    theme,
                    narrow,
                )
                .key("composer"),
            );
        }
    }
    pane.child(under)
}
