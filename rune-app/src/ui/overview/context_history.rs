//! Bot Context change history list with expandable before/after, Undo, and paging.
//!
//! Mirrors `ContextHistory.tsx` and `ContextChangeEntry.tsx`.

use chrono::Utc;
use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, Tone, focusable, icons, radius, size, space};
use super::context_state::BotContextSession;
use crate::model::context::{
    BotContextChange, BotContextItem, action_label, section_label, trigger_label,
};
use crate::model::overview::text as ov_text;

pub fn view(ses: &BotContextSession, theme: &Theme) -> El {
    let h = &ses.history;
    let mut out = col().w_full().gap(space::S);

    if let Some(err) = &h.error {
        out = out.child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    text(err.clone())
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.danger)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(kit::small_button(
                    theme,
                    "ctx-history-retry",
                    None,
                    "Retry",
                    Look::Quiet,
                    |s: &mut State| s.load_context_history(false),
                )),
        );
    }

    match &h.changes {
        None if h.error.is_none() => {
            out = out.child(
                row()
                    .w_full()
                    .gap(space::S)
                    .center_y()
                    .py(space::S)
                    .child(kit::spinner_ring(theme, 13.0, theme.accent, false))
                    .child(
                        text("Loading history…")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted),
                    ),
            );
        }
        Some(list) if list.is_empty() => {
            out = out.child(
                text("No changes yet.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            );
        }
        Some(list) => {
            for change in list {
                out = out.child(entry(ses, change, theme));
            }
        }
        None => {}
    }

    if let Some(err) = &h.older_error {
        out = out.child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    text(err.clone())
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.danger)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(kit::small_button(
                    theme,
                    "ctx-history-older-retry",
                    None,
                    "Retry",
                    Look::Quiet,
                    |s: &mut State| s.load_context_history(true),
                )),
        );
    } else if matches!(&h.cursor, Some(Some(_))) {
        let label = if h.loading_older {
            "Loading older changes…"
        } else {
            "Show older"
        };
        let mut more = kit::small_button(
            theme,
            "ctx-history-more",
            None,
            label,
            Look::Quiet,
            |s: &mut State| s.load_context_history(true),
        );
        if h.loading_older {
            more = more.disabled(true).opacity(0.45);
        }
        out = out.child(row().w_full().justify_center().child(more));
    } else if matches!(&h.cursor, Some(None)) && h.changes.as_ref().is_some_and(|c| !c.is_empty()) {
        out = out.child(
            text("No older changes.")
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .align(rune::Align::Center)
                .w_full()
                .py(space::XS),
        );
    }

    out
}

fn flags(item: &BotContextItem) -> String {
    let mut parts = vec![section_label(&item.section).to_owned(), item.status.clone()];
    if item.pinned {
        parts.push("pinned".to_owned());
    }
    parts.join(", ")
}

fn moved(before: Option<&BotContextItem>, after: Option<&BotContextItem>) -> String {
    let (Some(b), Some(a)) = (before, after) else {
        return String::new();
    };
    let mut parts = Vec::new();
    if b.status != a.status {
        parts.push(format!("{} → {}", b.status, a.status));
    }
    if b.section != a.section {
        parts.push(format!(
            "{} → {}",
            section_label(&b.section),
            section_label(&a.section)
        ));
    }
    if b.pinned != a.pinned {
        parts.push(if a.pinned { "pinned" } else { "unpinned" }.to_owned());
    }
    parts.join(" · ")
}

fn side(label: &str, item: &BotContextItem, theme: &Theme) -> El {
    text(format!("{label}: {} ({})", item.text, flags(item)))
        .font(theme.text(size::TINY, 400.0))
        .color(theme.muted)
        .wrap()
        .w_full()
}

fn entry(ses: &BotContextSession, change: &BotContextChange, theme: &Theme) -> El {
    let open = ses.history.open_ids.contains(&change.id);
    let item = change.after.as_ref().or(change.before.as_ref());
    let rewritten = matches!(
        (&change.before, &change.after),
        (Some(b), Some(a)) if b.text != a.text
    );
    let note = moved(change.before.as_ref(), change.after.as_ref());
    let can_undo = !change.undone && change.action != "undo";
    let when = ov_text::from_ms(change.created_at)
        .map_or_else(|| "recently".to_owned(), |at| ov_text::ago(at, Utc::now()));
    let actor = if change.actor == "user" {
        "you"
    } else {
        "the bot"
    };
    let chev = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };

    let toggle_id = change.id.clone();
    let mut left = col().grow(1.0).min_w(0.0).gap(space::XS).child(
        row()
            .w_full()
            .gap(space::XS + 2.0)
            .items_start()
            .child(icons::view(chev, 13.0, theme.faint))
            .child(
                text(format!(
                    "{} by {actor} · {} · {when}",
                    action_label(&change.action),
                    trigger_label(&change.trigger)
                ))
                .font(theme.text(size::TINY, 500.0))
                .color(theme.fg)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            ),
    );
    if let Some(it) = item
        && !(open && rewritten)
    {
        let mut t = text(it.text.clone())
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full();
        if !open {
            t = t.max_lines(2);
        }
        left = left.child(t);
    }
    if !note.is_empty() {
        left = left.child(
            text(note)
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .wrap(),
        );
    }

    let toggle = focusable(row(), theme)
        .key(format!("ctx-change-{}", change.id))
        .grow(1.0)
        .min_w(0.0)
        .px(space::S + 2.0)
        .py(space::S)
        .radius(radius::M)
        .hover_fill(theme.fg.alpha(0.03))
        .role("button")
        .label(format!("{} {}", action_label(&change.action), when))
        .on_press(move |s: &mut State| {
            if let Some(ses) = s.overview.context_session.as_mut()
                && !ses.history.open_ids.remove(&toggle_id)
            {
                ses.history.open_ids.insert(toggle_id.clone());
            }
        })
        .child(left);

    let mut head_row = row().w_full().items_start().gap(space::S).child(toggle);
    if change.undone {
        head_row = head_row.child(
            text("Undone")
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .px(space::S)
                .py(space::S),
        );
    } else if can_undo {
        let undo_id = change.id.clone();
        let mut undo_btn = kit::small_button(
            theme,
            &format!("ctx-undo-{}", change.id),
            None,
            "Undo",
            Look::Quiet,
            move |s: &mut State| s.undo_context_change(undo_id.clone()),
        );
        if ses.history.busy_id.is_some() {
            undo_btn = undo_btn.disabled(true).opacity(0.45);
        }
        head_row = head_row.child(col().pr(space::S).pt(space::S).child(undo_btn));
    }

    let mut card = col()
        .w_full()
        .radius(radius::M)
        .fill(theme.fg.alpha(if theme.dark { 0.025 } else { 0.03 }))
        .border(1.0, theme.hairline)
        .child(head_row);

    if open {
        let mut details = col()
            .w_full()
            .px(space::S + 2.0)
            .pb(space::S + 2.0)
            .gap(space::XS + 2.0);
        if rewritten && let (Some(b), Some(a)) = (&change.before, &change.after) {
            details = details
                .child(side("Before", b, theme))
                .child(side("After", a, theme));
        } else if let Some(it) = item {
            details = details.child(
                text(flags(it))
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint),
            );
        }
        if let Some(quote) = change.quote.as_deref().filter(|q| !q.is_empty()) {
            details = details.child(
                col()
                    .w_full()
                    .pl(space::S)
                    .border_sides([0.0, 0.0, 0.0, 2.0], theme.border)
                    .child(
                        text(quote.to_owned())
                            .font(theme.text(size::TINY, 400.0))
                            .color(theme.faint)
                            .wrap(),
                    ),
            );
        }
        card = card.child(details);
    }

    if let Some((err_id, msg)) = &ses.history.undo_error
        && err_id == &change.id
    {
        card = card.child(
            col()
                .w_full()
                .px(space::S + 2.0)
                .pb(space::S)
                .child(kit::notice(
                    theme,
                    "ctx-undo-error",
                    Tone::Danger,
                    msg.clone(),
                )),
        );
    }
    card
}
