//! One transcript row: which view a row kind gets.

mod cards;
mod tool;

use chrono::NaiveDate;
use rune::{El, Tx, col, row, text};

use super::kit::{self, Prose, Theme, radius, size, space};
use super::{State, chat, time};
use crate::model::rows::{Gap, Row, RowKind, TurnStatus};

use tool::fold;

fn above(gap: Gap) -> f32 {
    match gap {
        Gap::Turn => space::XXL,
        Gap::Block => space::L,
        Gap::Tight => space::XS,
    }
}

pub fn view(s: &State, r: &Row, theme: &Theme, narrow: bool, today: NaiveDate) -> El {
    let open = s.expanded.contains(&r.key);
    let key = r.key.as_str();
    let body = match &r.kind {
        RowKind::Day(stamp) => day(theme, &time::day_label(stamp, today)),
        RowKind::User { text, at, telegram } => user(theme, key, text, at, *telegram),
        RowKind::Worker(report, at) => cards::worker(s, theme, key, report, at, open),
        RowKind::Ping { name, body, at } => cards::ping(theme, key, name, body, at, open),
        RowKind::Mailbox(mail, at) => cards::mailbox(theme, key, mail, at, open),
        RowKind::Mail {
            peer,
            body,
            keep_breaks,
            at,
            sent,
        } => cards::mail(
            s,
            theme,
            key,
            peer,
            (body, *keep_breaks),
            at,
            sent.as_ref(),
            open,
        ),
        RowKind::Origin {
            badge,
            title,
            session_id,
            task,
            body,
            at,
        } => cards::origin(
            s,
            theme,
            key,
            (badge, title, *task),
            session_id.as_deref(),
            body,
            at,
            open,
        ),
        RowKind::Access(request) => cards::access(s, theme, request),
        RowKind::Quota(limit) => cards::quota(theme, key, limit, open),
        RowKind::Reply { text } => kit::markdown::<State>(theme, key, text, Prose::default()),
        RowKind::Thinking { text } => thinking(theme, key, text, open),
        RowKind::Tool { call, running } => tool::view(theme, key, call, *running, open),
        RowKind::Turn {
            fold,
            status,
            open,
            can_toggle,
        } => turn(theme, key, fold, *status, *open, *can_toggle),
        RowKind::Compaction { summary } => compaction(theme, key, summary, open),
        RowKind::Note {
            title,
            text,
            failed,
        } => cards::note(theme, key, title, text, *failed, open),
    };
    col()
        .w_full()
        .items_center()
        .pt(above(r.gap))
        .child(chat::column(narrow).child(body))
}

fn day(theme: &Theme, label: &str) -> El {
    row().w_full().justify_center().child(
        text(label.to_owned())
            .font(theme.text(size::SMALL, 600.0))
            .color(theme.faint),
    )
}

/// What the person wrote: a bubble at the right.
fn user(theme: &Theme, key: &str, message: &str, at: &str, telegram: bool) -> El {
    let prose = Prose {
        breaks: true,
        ..Prose::default()
    };
    let bubble = col()
        .max_w_full()
        .px(space::L)
        .py(space::M)
        .radius(radius::L)
        .fill(theme.user_surface)
        .border(1.0, theme.user_border)
        .child(kit::markdown::<State>(theme, key, message, prose));
    let mut foot = row().gap(space::S).center_y();
    if telegram {
        foot = foot.child(kit::meta_line(
            theme,
            &kit::icons::PLANE,
            "via Telegram",
            theme.faint,
        ));
    }
    col()
        .w_full()
        .items_end()
        .gap(space::XS)
        .pl(space::XXL + space::XXL)
        .child(bubble)
        .child(foot.child(kit::stamp(theme, &time::clock(at))))
}

/// The line a turn's steps fold into.
fn turn(
    theme: &Theme,
    key: &str,
    fold_key: &str,
    status: TurnStatus,
    open: bool,
    can_toggle: bool,
) -> El {
    let (label, color) = match status {
        TurnStatus::Running => ("Working…", theme.working),
        TurnStatus::Done => ("Worked", theme.faint),
        TurnStatus::Interrupted => ("Interrupted", theme.muted),
        TurnStatus::Failed => ("Failed", theme.danger),
    };
    let fold_key = fold_key.to_owned();
    // Not the row's own key: a click aimed at it has to reach the line, not the row.
    let element = format!("fold-{key}");
    let held = element.clone();
    let press = can_toggle.then_some({
        move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(held.clone());
            s.toggle_turn(&fold_key);
        }
    });
    kit::fold_line(theme, &element, label, color, open, press)
}

fn thinking(theme: &Theme, key: &str, body: &str, open: bool) -> El {
    let element = format!("think-{key}");
    let row_key = key.to_owned();
    let held = element.clone();
    let press = move |s: &mut State, tx: &mut Tx| {
        tx.keep_on_screen(held.clone());
        s.toggle(&row_key);
    };
    let head = kit::fold_line(theme, &element, "Thought", theme.faint, open, Some(press));
    if !open {
        return head;
    }
    let (shown, _) = fold(body, 40, 4000);
    col().w_full().gap(space::S).child(head).child(
        col().w_full().pl(space::L).child(
            text(shown)
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .wrap()
                .selectable(true),
        ),
    )
}

fn compaction(theme: &Theme, key: &str, summary: &str, open: bool) -> El {
    let element = format!("line-{key}");
    let row_key = key.to_owned();
    let held = element.clone();
    let press = (!summary.is_empty()).then_some({
        move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(held.clone());
            s.toggle(&row_key);
        }
    });
    let divider = kit::divider(theme, &element, "Context compacted", open, press);
    if !open || summary.is_empty() {
        return divider;
    }
    col().w_full().gap(space::M).child(divider).child(
        col()
            .w_full()
            .px(space::L)
            .py(space::M)
            .radius(radius::L)
            .fill(theme.panel)
            .border(1.0, theme.hairline)
            .child(kit::markdown::<State>(
                theme,
                key,
                summary,
                Prose {
                    card: true,
                    breaks: false,
                },
            )),
    )
}
