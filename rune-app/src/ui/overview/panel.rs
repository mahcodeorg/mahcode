//! The panel: its bar, who the bot is, and the sections under each other.

use rune::{Color, El, ScrollSpec, Shadow, Span, Tx, col, row, text};

use super::super::kit::{self, Look, Theme, Tone, avatar, icons, radius, size, space};
use super::super::{State, sidebar};
use super::{Place, WIDTH, compaction, context_state, context_view, lists, processes, sections};
use crate::model::types::Bot;

/// What the bot is doing, in the web's words.
pub(super) fn status(s: &State, bot: &Bot) -> (String, Tone) {
    let running = s
        .overview
        .store
        .managed(&bot.session_id)
        .iter()
        .filter(|x| x.running())
        .count();
    let kind = bot.attention.as_ref().and_then(|a| {
        a.as_str()
            .or_else(|| a.get("kind").and_then(|k| k.as_str()))
    });
    let (words, tone) = if bot.summarizing {
        ("Summarizing", Tone::Accent)
    } else if bot.compacting {
        ("Compacting…", Tone::Accent)
    } else if kind == Some("permission") {
        ("needs permission", Tone::Warn)
    } else if kind == Some("question") {
        ("needs input", Tone::Warn)
    } else if bot.details.access_waiting > 0 {
        ("asks for a folder", Tone::Warn)
    } else if bot.running() {
        ("working", Tone::Working)
    } else if bot.details.quota_blocked.is_some() {
        ("quota limit", Tone::Warn)
    } else if running == 1 {
        ("waiting on 1 session", Tone::Accent)
    } else if running > 1 {
        return (format!("waiting on {running} sessions"), Tone::Accent);
    } else if bot.status == "faulted" {
        ("faulted", Tone::Danger)
    } else if bot.unread {
        ("unread", Tone::Success)
    } else {
        ("idle", Tone::Neutral)
    };
    (words.to_owned(), tone)
}

fn profile(s: &State, bot: &Bot, theme: &Theme) -> El {
    let (words, tone) = status(s, bot);
    let models = s.overview.store.models().data.unwrap_or_default();
    let model = bot
        .selected_model
        .as_deref()
        .map(|id| crate::model::overview::text::model_name(id, models));
    let outer_radius = (96.0_f32 * 0.23).round();
    let running_managed = s
        .overview
        .store
        .managed(&bot.session_id)
        .iter()
        .filter(|x| x.running())
        .count();
    let mut picture = if !bot.compacting && !bot.summarizing && bot.running() {
        avatar::snake(
            theme,
            avatar::Snake::Working,
            "overview-avatar",
            outer_radius,
            avatar::tile(sidebar::face(bot), 92.0, (0.0, Color::TRANSPARENT), theme),
        )
    } else if !bot.compacting
        && !bot.summarizing
        && bot.attention.is_none()
        && bot.details.access_waiting == 0
        && running_managed > 0
    {
        avatar::snake(
            theme,
            avatar::Snake::Waiting,
            "overview-avatar",
            outer_radius,
            avatar::tile(sidebar::face(bot), 92.0, (0.0, Color::TRANSPARENT), theme),
        )
    } else {
        avatar::tile(
            sidebar::face(bot),
            96.0,
            (1.0, theme.border.alpha(0.6)),
            theme,
        )
        .key("overview-avatar")
    };
    if bot.compacting || bot.summarizing {
        picture = avatar::ring(
            theme,
            avatar::Ring::Compacting,
            "overview-avatar-ring",
            outer_radius,
            picture,
        );
    }
    let status_color = if tone == Tone::Neutral {
        theme.faint
    } else {
        theme.shades(tone).ink
    };
    let line = match &model {
        Some(model) => format!("{words} · {model}"),
        None => words.clone(),
    };
    // The status words keep their tone; the model reads faint after the separator.
    let spans = match model {
        Some(_) => vec![
            Span::new(0, words.len()).color(status_color),
            Span::new(words.len(), line.len()).color(theme.faint),
        ],
        None => vec![Span::new(0, words.len()).color(status_color)],
    };
    let status_line = rune::rich(line, spans)
        .font(theme.text(size::TINY, 400.0))
        .truncate()
        .min_w(0.0);
    let mut words_col = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(bot.name.clone())
            .font(theme.text(size::UI, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    if !bot.description.is_empty() {
        words_col = words_col.child(
            text(bot.description.clone())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .wrap()
                .max_lines(2),
        );
    }
    row()
        .key("overview-profile")
        .w_full()
        .px(4.0)
        .gap(12.0)
        .center_y()
        .child(picture)
        .child(words_col.child(status_line))
}

fn working(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> Vec<El> {
    let mut cards = Vec::new();
    // Point 7: only push slots that are actually visible or closing so closed cards take 0 gap.
    if s.overview.update_card.bot_id == bot.id
        && s.overview.update_card.phase != context_state::UpdatePhase::Hidden
    {
        cards.push(context_view::update_card(s, bot, theme, reduced_motion));
    }
    if bot.summarizing {
        cards.push(compaction::summarizing_card(s, bot, theme, reduced_motion));
    } else if bot.compacting || s.overview.compaction_was_running.contains(&bot.session_id) {
        cards.push(compaction::card(s, bot, theme, reduced_motion));
    }
    cards
}

pub fn view(
    s: &State,
    bot: &Bot,
    theme: &Theme,
    place: Place,
    reduced_motion: bool,
    max_h: f32,
) -> El {
    let refresh = kit::icon_button(
        theme,
        "overview-refresh",
        &icons::REFRESH,
        "Refresh bot overview",
        State::overview_refresh,
    );
    let leading = (place == Place::Page).then(|| {
        kit::icon_button(
            theme,
            "overview-back",
            &icons::BACK,
            "Back to the chat",
            move |s: &mut State| s.set_overview_open(place, false),
        )
    });
    let collapse = (place != Place::Page).then(|| {
        kit::icon_button(
            theme,
            "overview-collapse",
            &icons::CHEVRON_UP,
            "Collapse overview",
            move |s: &mut State| s.set_overview_open(place, false),
        )
    });
    let header = if place == Place::Page {
        kit::title_bar(theme, leading, "Bot overview", None, vec![refresh])
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
    } else {
        row()
            .w_full()
            .h(36.0)
            .shrink_by(0.0)
            .pl(14.0)
            .pr(space::S)
            .gap(4.0)
            .center_y()
            .child(
                rune::text("BOT OVERVIEW")
                    .font(theme.text(size::TINY, 600.0))
                    .color(theme.faint)
                    .grow(1.0),
            )
            .child(refresh)
            .children(collapse)
    };
    let content_pad = if place == Place::Page { space::M } else { 0.0 };
    let failed = s
        .overview
        .said
        .as_ref()
        .filter(|(about, _, failed)| about == &bot.id && *failed)
        .map(|(_, words, _)| {
            kit::error(theme, "overview-part-failed", words, None::<fn(&mut State)>)
        });
    let [context, settings] = sections::context(s, bot, theme, reduced_motion);
    let mut parts: Vec<(&'static str, El)> = Vec::new();
    parts.push(("profile", profile(s, bot, theme)));
    let working = working(s, bot, theme, reduced_motion);
    if !working.is_empty() {
        let mut cards = col().w_full().gap(space::S);
        for card in working {
            cards = cards.child(card);
        }
        parts.push(("working", cards));
    }
    if let Some(part) = sections::access(s, bot, theme) {
        parts.push(("access", part));
    }
    parts.push(("context", context));
    parts.push(("settings", settings));
    if let Some(part) = sections::personal(s, bot, theme) {
        parts.push(("personal", part));
    }
    if let Some(part) = sections::bot_context(s, bot, theme) {
        parts.push(("bot-context", part));
    }
    parts.push(("schedules", sections::schedules(s, bot, theme)));
    if let Some(part) = sections::mailbox(s, bot, theme) {
        parts.push(("mailbox", part));
    }
    if let Some(part) = lists::sessions(s, bot, theme, reduced_motion) {
        parts.push(("sessions", part));
    }
    if let Some(part) = processes::view(s, bot, theme, reduced_motion) {
        parts.push(("processes", part));
    }
    if let Some(part) = lists::mcp(s, bot, theme, reduced_motion) {
        parts.push(("mcp", part));
    }
    if let Some(part) = lists::quota(s, bot, theme) {
        parts.push(("quota", part));
    }
    let mut content = col()
        .key("overview-content")
        .w_full()
        .px(10.0)
        .pt(content_pad)
        .pb(if place == Place::Page && theme.insets.keyboard == 0.0 {
            space::S + theme.insets.bottom
        } else {
            space::S
        })
        .gap(0.0);
    if let Some(failed) = failed {
        content = content.child(col().w_full().py(4.0).px(4.0).child(failed));
    }
    for (i, (name, part)) in parts.into_iter().enumerate() {
        let mut wrap = col().key(format!("overview-part-{name}")).w_full();
        if i > 0 {
            wrap = wrap.child(row().w_full().px(4.0).child(kit::rule(theme)));
        }
        content = content.child(wrap.child(col().w_full().py(4.0).child(part)));
    }

    let shown = bot.id.clone();
    let hidden = bot.id.clone();
    // On the floating card the scroll gives up space under the title bar instead of growing.
    let scroll = {
        let scroll = col()
            .key("overview-scroll")
            .w_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(content);
        if place == Place::Page {
            scroll.grow(1.0)
        } else {
            scroll.shrink_by(1.0)
        }
    };
    let mut pane = col()
        .key(format!("overview-{}", bot.id))
        .min_h(0.0)
        .shrink_by(0.0)
        .fill(theme.panel)
        .label("Bot overview")
        .on_mount(move |s: &mut State, _: &mut Tx| s.overview_shown(&shown))
        .on_unmount(move |s: &mut State, _: &mut Tx| s.overview_hidden(&hidden))
        .child(header)
        .child(scroll);
    pane = match place {
        Place::Page => pane
            .w_full()
            .h_full()
            .pt(theme.insets.strip_top)
            .pb(theme.insets.keyboard),
        _ => pane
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
                color: Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.5 } else { 0.1 }),
                inset: false,
            }),
    };
    pane
}

/// A quiet button that sits in a section's header.
pub(super) fn head_button<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    on_press: impl rune::IntoPressHandler<M>,
) -> El {
    kit::small_button(theme, key, None, label, Look::Quiet, on_press)
}
