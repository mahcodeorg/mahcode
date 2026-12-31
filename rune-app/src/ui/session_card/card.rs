//! The card itself: its bar and the sections in the web's order.

use rune::{El, ScrollSpec, Shadow, Tx, col, row, text};

use super::super::State;
use super::super::kit::{self, MenuEntry, Theme, icons, radius, size, space};
use super::super::overview::{Place, compaction_card, lists as parts, processes};
use super::{WIDTH, info, lists};
use crate::model::session_card::Summary;

const MENU_KEY: &str = "session-card-menu";

fn delete_allowed(s: &State, session_id: &str) -> bool {
    // Delete has `/delete`; a private session has no message box to type it in.
    s.overview.store.session(session_id).is_some_and(|x| {
        x.private
            && !x.running()
            && x.owner_session_id
                .as_deref()
                .is_some_and(|o| s.bots.iter().any(|b| b.session_id == o))
    })
}

fn header(s: &State, theme: &Theme, session_id: &str, place: Place) -> El {
    let delete = delete_allowed(s, session_id);
    let mut header = row()
        .w_full()
        .h(36.0)
        .shrink_by(0.0)
        .pl(14.0)
        .pr(space::S)
        .gap(4.0)
        .center_y()
        .child(
            text("OVERVIEW")
                .font(theme.text(size::TINY, 600.0))
                .color(theme.faint)
                .grow(1.0),
        );
    let id = session_id.to_owned();
    if place == Place::Beside {
        header = header.child(kit::icon_button(
            theme,
            "session-card-collapse",
            &icons::CHEVRON_UP,
            "Collapse overview",
            move |s: &mut State| s.set_overview_open(place, false),
        ));
    } else {
        header = header.child(kit::icon_button(
            theme,
            "session-card-refresh",
            &icons::REFRESH,
            "Refresh overview",
            move |s: &mut State| s.session_overview_refresh(&id),
        ));
    }
    if place == Place::Beside || delete {
        header = header.child(kit::icon_button(
            theme,
            "session-card-options",
            &icons::MORE_HORIZONTAL,
            "Overview options",
            |s: &mut State| s.session_card.menu_open = !s.session_card.menu_open,
        ));
    }
    header
}

/// The floating options menu of the open session card, mounted at the window root so the card's
/// rounded clip and low-height cap never cut it.
pub fn menu(s: &State, theme: &Theme, place: Place) -> Option<El> {
    if !s.session_card.menu_open || !s.overview.open_in(place) {
        return None;
    }
    let session_id = super::session_in_front(s)?;
    let delete = delete_allowed(s, session_id);
    let id = session_id.to_owned();
    let mut entries: Vec<MenuEntry<State>> = Vec::new();
    if place == Place::Beside {
        entries.push(MenuEntry::item(
            "session-card-menu-collapse",
            "Collapse",
            Some(&icons::CHEVRON_UP),
            move |s: &mut State, tx: &mut Tx| {
                s.session_card.menu_open = false;
                s.set_overview_open(place, false);
                tx.focus("overview-toggle", false);
            },
        ));
        let refresh = id.clone();
        entries.push(MenuEntry::item(
            "session-card-menu-refresh",
            "Refresh",
            Some(&icons::REFRESH),
            move |s: &mut State, tx: &mut Tx| {
                s.session_card.menu_open = false;
                s.session_overview_refresh(&refresh);
                tx.focus("session-card-options", false);
            },
        ));
    }
    if delete {
        entries.push(MenuEntry::item(
            "session-card-menu-delete",
            "Delete",
            Some(&icons::TRASH),
            move |s: &mut State, _: &mut Tx| {
                s.session_card.menu_open = false;
                s.overview.sheet.close_now();
                s.overview.set_open(Place::Over, false);
                s.ask_delete(&id);
            },
        ));
    }
    if entries.is_empty() {
        return None;
    }
    Some(kit::menu(
        theme,
        kit::MenuSpec {
            key: MENU_KEY,
            label: "Overview options",
            anchor: kit::MenuAnchor::KeyEnd("session-card-options".to_owned()),
            width: 180.0,
        },
        entries,
        |s: &mut State, tx: &mut Tx| {
            s.session_card.menu_open = false;
            tx.focus("session-card-options", false);
        },
    ))
}

fn said(s: &State, theme: &Theme, session_id: &str) -> Option<El> {
    let (about, words, failed) = s.overview.said.as_ref()?;
    (*failed && about == session_id).then(|| {
        col().w_full().px(4.0).py(4.0).child(kit::error(
            theme,
            "session-card-failed",
            words,
            None::<fn(&mut State)>,
        ))
    })
}

fn rule(theme: &Theme) -> El {
    col().w_full().px(10.0).py(4.0).child(kit::rule(theme))
}

pub fn view(
    s: &State,
    session_id: &str,
    theme: &Theme,
    place: Place,
    reduced_motion: bool,
    max_h: f32,
) -> El {
    let session = s.overview.store.session(session_id);
    let empty = Summary::default();
    let summary = s.session_card.summary(session_id).unwrap_or(&empty);
    let mut content = col().key("session-card-content").w_full().px(4.0).pb(4.0);
    content = content.children(said(s, theme, session_id));
    let compacting = session.is_some_and(|x| x.compacting && !x.summarizing);
    if compacting || s.overview.compaction_was_running.contains(session_id) {
        content = content.child(compaction_card::card_of(
            s,
            session_id,
            compacting,
            theme,
            reduced_motion,
        ));
    }
    let sheet = place == Place::Page;
    // A phone's bar already says whose it is and where it came from.
    if !sheet {
        for item in info::rows(s, theme, session_id) {
            content = content.child(item);
        }
        content = content.child(rule(theme));
    }
    for item in lists::changes(s, theme, session_id, summary, sheet) {
        content = content.child(item);
    }
    for item in lists::subagents(s, theme, summary, reduced_motion, sheet) {
        content = content.child(item);
    }
    for item in lists::sessions(s, theme, session_id, reduced_motion, sheet) {
        content = content.child(item);
    }
    content = content.children(processes::of_session(s, session_id, theme, reduced_motion));
    content = content.child(rule(theme));
    for item in lists::mcp(s, session_id, theme, reduced_motion, sheet) {
        content = content.child(item);
    }
    let model = s.session_model(session_id);
    if let Some(model) = &model {
        content = content.children(parts::quota(s, model, theme));
    }
    let scroll = col()
        .key("session-card-scroll")
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(content);
    let shown = session_id.to_owned();
    let hidden = session_id.to_owned();
    // The model names the quota meter that is read, so another one mounts the card again.
    let key = format!(
        "session-card-{session_id}-{}",
        model.as_deref().unwrap_or("")
    );
    let card = col()
        .key(key)
        .min_h(0.0)
        .shrink_by(0.0)
        .label("Session overview")
        .on_mount(move |s: &mut State, _: &mut Tx| s.session_card_mounted(&shown))
        .on_unmount(move |s: &mut State, _: &mut Tx| {
            s.session_card_unmounted();
            s.overview_hidden(&hidden);
        })
        .child(header(s, theme, session_id, place))
        .child(scroll);
    match place {
        Place::Page => card.w_full().max_h(max_h),
        _ => card
            .fill(theme.panel)
            .w(WIDTH)
            .max_h(max_h)
            .radius(radius::L)
            .clip_rounded(radius::L)
            .border(1.0, theme.border.alpha(0.6))
            .box_shadow(Shadow {
                x: 0.0,
                y: 20.0,
                blur: 25.0,
                spread: -5.0,
                color: rune::Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.5 } else { 0.1 }),
                inset: false,
            }),
    }
}
