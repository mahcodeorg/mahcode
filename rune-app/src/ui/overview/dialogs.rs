//! The full list of managed sessions and the question before a delete.

use rune::{El, ScrollSpec, col};

use super::super::State;
use super::super::kit::{self, Theme, space};
use super::lists::session_entry;

/// What lies over the window, in the order it is drawn.
pub fn view(s: &State, theme: &Theme, width: f32, height: f32, reduced_motion: bool) -> Vec<El> {
    let mut over = Vec::new();
    over.extend(list(s, theme, reduced_motion));
    over.extend(super::compaction::dialog(
        s,
        theme,
        width,
        height,
        reduced_motion,
    ));
    over.extend(super::context_view::dialog(s, theme, width));
    if let Some(deleting) = &s.overview.deleting {
        over.push(kit::confirm(
            theme,
            kit::Confirm {
                key: "delete-dialog",
                title: "Delete session?",
                message: format!(
                    "{} and its history will be permanently deleted. This cannot be undone.",
                    deleting.title
                ),
                confirm: "Delete",
                busy: deleting.busy,
                error: deleting.error.clone(),
            },
            State::cancel_delete,
            State::confirm_delete,
        ));
    }
    over
}

fn list(s: &State, theme: &Theme, reduced_motion: bool) -> Option<El> {
    if !s.overview.list_open {
        return None;
    }
    let bot = s.bot()?;
    let all = s.overview.store.managed(&bot.session_id);
    let query = s.overview.query.text.trim().to_lowercase();
    let found: Vec<_> = all
        .iter()
        .filter(|x| {
            query.is_empty()
                || [
                    x.title.as_deref(),
                    Some(x.agent.as_str()),
                    Some(x.status.as_str()),
                    x.attention(),
                ]
                .into_iter()
                .flatten()
                .any(|field| field.to_lowercase().contains(&query))
        })
        .collect();
    let running = all.iter().filter(|x| x.running()).count();
    let mut summary = format!("{} total", all.len());
    if running > 0 {
        summary.push_str(&format!(" · {running} running"));
    }
    if !query.is_empty() {
        summary.push_str(&format!(" · {} matching", found.len()));
    }
    let mut rows = col().w_full().px(space::S).pb(space::S).gap(space::HAIR);
    if found.is_empty() {
        let message = if all.is_empty() {
            "No worker sessions yet."
        } else {
            "No sessions match your filter."
        };
        rows = rows.child(kit::note(theme, message, theme.faint).padding(space::L));
    }
    for session in found {
        rows = rows.child(session_entry(
            s,
            theme,
            session,
            "all-",
            reduced_motion,
            false,
        ));
    }
    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .px(space::L)
                .pb(space::S)
                .child(kit::search_field(
                    theme,
                    kit::Search {
                        key: "session-filter",
                        value: &s.overview.query,
                        placeholder: "Filter sessions by title, agent, or status…",
                        autofocus: false,
                    },
                    |s: &mut State| &mut s.overview.query,
                    |_, _| {},
                )),
        )
        .child(
            col()
                .key("session-list")
                .w_full()
                .h(420.0)
                .min_h(0.0)
                .shrink_by(1.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(rows),
        );
    Some(kit::dialog(
        theme,
        kit::Dialog {
            key: "sessions-dialog",
            title: "Managed Sessions",
            subtitle: Some(summary),
            width: 560.0,
            body,
            footer: None,
        },
        |s: &mut State| s.overview.list_open = false,
    ))
}
