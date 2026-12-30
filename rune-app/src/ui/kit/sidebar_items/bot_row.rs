//! Bot row component for the sidebar.

use rune::{Color, El, IntoPressHandler, col, el, row, text};

use super::super::theme::{radius, size, space};
use super::super::{Theme, avatar, focusable, icons};
use super::{GaugeTone, context_gauge, model_pill, ring_color, selection_bar};

/// Optional notice badge and avatar ring on a bot row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotNotice {
    None,
    Unread,
    Attention,
    Compacting,
    Compacted,
    Working,
    Waiting,
}

/// Plain data for a [`bot_row`].
pub struct BotRowData<'a> {
    pub face: avatar::Face<'a>,
    pub name: &'a str,
    /// Project name chip shown beside the bot's name in flat cross-project views.
    pub project: Option<&'a str>,
    pub status: Option<(&'a str, Color)>,
    pub role: Option<&'a str>,
    pub gauge_ratio: Option<f32>,
    pub gauge_label: &'a str,
    pub gauge_tone: GaugeTone,
    pub model: Option<(&'a str, &'a str)>,
    pub counts: &'a str,
    pub ago: &'a str,
    pub notice: BotNotice,
    pub selected: bool,
    /// Keeps the end of the name line clear for the row's menu button.
    pub menu_room: bool,
    /// Keeps the end of the last line clear for the managed sessions toggle button.
    pub sessions_room: bool,
}

/// Trailing round notice badge (`!` for a new reply, `?` for a question, an icon once
/// compacted).
fn notice_badge(theme: &Theme, notice: BotNotice) -> Option<El> {
    match notice {
        BotNotice::Unread => Some(
            row()
                .size(28.0, 28.0)
                .shrink_by(0.0)
                .radius(radius::PILL)
                .center()
                .fill(theme.success.alpha(0.15))
                .border(1.0, theme.success.alpha(0.45))
                .child(text("!").font(theme.text(16.0, 800.0)).color(theme.success)),
        ),
        BotNotice::Attention => Some(
            row()
                .size(28.0, 28.0)
                .shrink_by(0.0)
                .radius(radius::PILL)
                .center()
                .fill(theme.warn.alpha(0.15))
                .border(1.0, theme.warn.alpha(0.45))
                .child(text("?").font(theme.text(16.0, 800.0)).color(theme.warn)),
        ),
        BotNotice::Compacted => Some(
            row()
                .size(20.0, 20.0)
                .shrink_by(0.0)
                .radius(radius::PILL)
                .center()
                .fill(theme.accent.alpha(0.10))
                .border(1.0, theme.accent.alpha(0.30))
                .child(icons::view(&icons::COMPACT, 12.0, theme.accent.alpha(0.85))),
        ),
        _ => None,
    }
}

/// One bot row matching the web sidebar's density and hierarchy.
pub fn bot_row<M>(
    theme: &Theme,
    key: &str,
    data: BotRowData<'_>,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let outer_radius = (52.0_f32 * 0.23).round();
    let mut avatar_box = match data.notice {
        BotNotice::Working => avatar::snake(
            theme,
            avatar::Snake::Working,
            format!("{key}-avatar"),
            outer_radius,
            avatar::tile(data.face, 48.0, (0.0, Color::TRANSPARENT), theme),
        ),
        BotNotice::Waiting => avatar::snake(
            theme,
            avatar::Snake::Waiting,
            format!("{key}-avatar"),
            outer_radius,
            avatar::tile(data.face, 48.0, (0.0, Color::TRANSPARENT), theme),
        ),
        _ => {
            let ring_color = ring_color(theme, data.notice);
            let border = match ring_color {
                Some(c) => (2.0, c),
                None => (1.0, theme.border.alpha(0.6)),
            };
            avatar::tile(data.face, 52.0, border, theme).key(format!("{key}-avatar"))
        }
    };
    if let Some(kind) = match data.notice {
        BotNotice::Compacting => Some(avatar::Ring::Compacting),
        BotNotice::Attention => Some(avatar::Ring::Attention),
        BotNotice::Unread => Some(avatar::Ring::Unread),
        _ => None,
    } {
        avatar_box = avatar::ring(
            theme,
            kind,
            format!("{key}-avatar-ring"),
            outer_radius,
            avatar_box,
        );
    }

    let mut names = row().grow(1.0).min_w(0.0).gap(6.0).center_y().child(
        text(data.name.to_owned())
            .key(format!("{key}-name"))
            .font(theme.text(13.0, 600.0))
            .color(theme.fg)
            .truncate()
            .min_w(0.0),
    );
    if let Some(project) = data.project {
        names = names.child(
            row()
                .key(format!("{key}-project"))
                .max_w(96.0)
                .shrink_by(0.0)
                .radius(4.0)
                .px(6.0)
                .py(1.0)
                .fill(theme.fg.alpha(0.06))
                .child(
                    text(project.to_owned())
                        .font(theme.text(10.0, 500.0))
                        .color(theme.muted.alpha(0.8))
                        .truncate()
                        .min_w(0.0),
                ),
        );
    }

    let badge = notice_badge(theme, data.notice);

    let mut line1 = row()
        .w_full()
        .min_w(0.0)
        .h(18.0)
        .gap(space::S)
        .center_y()
        .child(names);
    if let Some((status_label, status_color)) = data.status {
        line1 = line1.child(
            text(status_label.to_owned())
                .key(format!("{key}-status"))
                .font(theme.text(size::TINY, 550.0))
                .color(status_color)
                .shrink_by(0.0),
        );
    }
    if data.menu_room && badge.is_none() {
        line1 = line1.child(el().w(16.0).shrink_by(0.0));
    }

    // What does not fit wraps onto a clipped second line, so it goes whole rather than cut.
    let mut facts = row()
        .grow(1.0)
        .min_w(0.0)
        .h(16.0)
        .flex_wrap()
        .gap(5.0)
        .center_y()
        .clip_rounded(0.0)
        .child(context_gauge(
            theme,
            data.gauge_ratio,
            data.gauge_label,
            data.gauge_tone,
        ));
    if let Some((model_label, family)) = data.model {
        facts = facts.child(model_pill(theme, model_label, family));
    }
    if !data.counts.is_empty() {
        facts = facts.child(
            text(data.counts.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }
    let mut line3 = row()
        .key(format!("{key}-facts"))
        .w_full()
        .min_w(0.0)
        .mt(2.0)
        .h(16.0)
        .gap(5.0)
        .center_y()
        .child(facts);
    if !data.ago.is_empty() {
        line3 = line3.child(
            text(data.ago.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }
    if data.sessions_room && badge.is_none() {
        line3 = line3.child(el().w(34.0).shrink_by(0.0));
    }

    let mut bottom_left = col().w_full().min_w(0.0);
    if let Some(role) = data.role
        && !role.is_empty()
    {
        bottom_left = bottom_left.child(
            row().w_full().min_w(0.0).h(16.0).center_y().child(
                text(role.to_owned())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .truncate()
                    .w_full(),
            ),
        );
    }
    bottom_left = bottom_left.child(line3);

    let middle = col()
        .key(format!("{key}-text"))
        .grow(1.0)
        .min_w(0.0)
        .child(line1)
        .child(bottom_left);

    let mut body = row()
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .child(avatar_box)
        .child(middle);
    // The badge is a column at the end of the whole row, over its full height.
    if let Some(badge) = badge {
        body = body.child(badge.key(format!("{key}-badge")));
        // The menu or sessions toggle button is pinned over the row's end, so the badge makes room.
        if data.sessions_room {
            body = body.child(el().w(34.0).shrink_by(0.0));
        } else if data.menu_room {
            body = body.child(el().w(16.0).shrink_by(0.0));
        }
    }

    let mut card = focusable(row(), theme)
        .hover_group()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .radius(8.0)
        .role("button")
        .label(data.name.to_owned())
        .on_press(on_press);
    card = card.child(body.grow(1.0).min_w(0.0));
    if data.selected {
        card.fill(theme.accent.alpha(0.12))
            .child(selection_bar(theme, 41.0, 11.5))
    } else {
        card.hover_fill(theme.hover)
    }
}
