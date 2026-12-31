//! A worker or normal session opened in the main area: its bar, transcript, and composer.

use std::rc::Rc;

use rune::{El, col, row};

use super::super::Role;
use super::super::kit::{self, Look, Theme, icons, space};
use super::super::{State, chat, composer, frame, session_card};
use super::Place;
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
    // Who runs it, and whether that is the bot this view sits on.
    let owner = session
        .and_then(|x| x.owner_session_id.as_deref())
        .and_then(|own| s.bots.iter().find(|b| b.session_id == own));
    let mine = bot.is_some_and(|bot| owner.is_some_and(|o| o.id == bot.id));
    // Only the sessions of the bot in front can be stopped or deleted from here.
    let mut actions = Vec::new();
    if let Some(x) = session.filter(|_| mine) {
        let id = x.id.clone();
        if !x.running() {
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
    // A phone has its own bar; a wide window has its tabs and the card, as in the web.
    let head = narrow.then(|| {
        frame::chat_bar::session(
            s,
            frame::chat_bar::Session {
                id,
                title: &title,
                compacting: session.is_some_and(|x| x.compacting && !x.summarizing),
                asking: session.is_some_and(|x| x.attention().is_some()),
                running: session.is_some_and(|x| x.running()),
            },
            theme,
            place,
            actions,
        )
        // Keyed by the session, so its `on_mount` reads again for the next one.
        .key(format!("session-head-{id}"))
    });
    let pane = chat::drop_target(col().w_full().h_full().min_h(0.0))
        .children(head.map(|head| chat::swipe_zone(narrow, head)));
    // Only the chat below keeps clear of the floating card.
    let inset = session_card::inset(s, place);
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
    let role = s.session_role(id);
    let summarizing = session.is_some_and(|x| x.summarizing);
    let has_attention = session.is_some_and(|x| x.attention().is_some());
    under = under.child(
        chat::swipe_zone(
            narrow,
            col().key("session-body").w_full().grow(1.0).min_h(0.0),
        )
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
        if role == Some(Role::Child) {
            under = under.child(
                row()
                    .key("session-child-view-only")
                    .w_full()
                    .justify_center()
                    .pt(space::S)
                    .pb(space::S.max(theme.insets.bottom))
                    .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                    .child(kit::meta_line(
                        theme,
                        &icons::BOT,
                        "Subagent sessions are view-only. Send input from the parent session.",
                        theme.faint,
                    )),
            );
        } else if role.is_some() {
            under = under.children(super::super::waiting_banner::view(
                s,
                id,
                theme,
                narrow,
                reduced_motion,
            ));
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
