//! The panel: its bar, who the bot is, and the sections under each other.

use rune::{Color, El, ScrollSpec, Shadow, Tx, col};

use super::super::kit::{self, Look, Theme, Tone, avatar, icons, radius, space};
use super::super::{State, sidebar};
use super::{Place, WIDTH, compaction, context_state, context_view, lists, sections};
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
    let picture = avatar::view(sidebar::face(bot), 64.0, theme);
    kit::card(theme)
        .key("overview-profile")
        .padding(space::M)
        .child(kit::profile(
            theme,
            kit::Profile {
                picture,
                name: &bot.name,
                description: &bot.description,
                status: (&words, tone),
                aside: model,
            },
        ))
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
    let settings_bot_id = bot.id.clone();
    let mut actions = vec![
        kit::icon_button(
            theme,
            "overview-settings",
            &icons::SETTINGS,
            "Bot settings",
            move |s: &mut State| {
                s.open_preferences(
                    &settings_bot_id,
                    crate::model::settings::SettingsPage::General,
                );
            },
        ),
        kit::icon_button(
            theme,
            "overview-refresh",
            &icons::REFRESH,
            "Refresh bot overview",
            State::overview_refresh,
        ),
    ];
    let leading = (place == Place::Page).then(|| {
        kit::icon_button(
            theme,
            "overview-back",
            &icons::BACK,
            "Back to the chat",
            move |s: &mut State| s.overview.set_open(place, false),
        )
    });
    if place != Place::Page {
        actions.push(kit::icon_button(
            theme,
            "overview-collapse",
            &icons::CLOSE,
            "Collapse overview",
            move |s: &mut State| s.overview.set_open(place, false),
        ));
    }
    let mut content = col().w_full().px(space::M).pb(space::L).gap(space::S);
    if let Some((about, words, failed)) = &s.overview.said
        && about == &bot.id
        && *failed
    {
        content = content.child(kit::error(
            theme,
            "overview-failed",
            words,
            None::<fn(&mut State)>,
        ));
    }
    content = content
        .child(profile(s, bot, theme))
        .children(working(s, bot, theme, reduced_motion))
        .children(sections::access(s, bot, theme))
        .child(sections::context(s, bot, theme, reduced_motion))
        .children(sections::personal(s, bot, theme))
        .children(sections::bot_context(s, bot, theme))
        .child(sections::schedules(s, bot, theme))
        .children(sections::mailbox(s, bot, theme))
        .children(lists::sessions(s, bot, theme))
        .children(lists::mcp(s, bot, theme))
        .children(lists::quota(s, bot, theme));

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
            .child(content.pt(space::M));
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
        .child(
            kit::title_bar(theme, leading, "Bot overview", None, actions)
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline),
        )
        .child(scroll);
    pane = match place {
        Place::Page => pane.w_full().h_full(),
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
