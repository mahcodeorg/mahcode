//! The Avatar page: preview header, category filters, shuffle button, and bundled avatar grid.

use super::OpenSession;

use rune::{El, col, row, text};

use crate::model::settings::draft::BotDraft;
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{self, Look, Theme, avatar, focusable, icons, radius, size, space};

struct AvatarItem {
    id: String,
    label: String,
    category: &'static str,
}

pub(crate) fn friendly_label(slug: &str) -> String {
    slug.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn items(personal: bool, filter: &str) -> Vec<AvatarItem> {
    let mut all: Vec<AvatarItem> = avatar::ROBOTS
        .iter()
        .enumerate()
        .map(|(i, (slug, _))| AvatarItem {
            id: format!("avatar:{}", 200 + i),
            label: friendly_label(slug),
            category: "animated",
        })
        .collect();
    if personal {
        for slug in ["haru", "iro", "miku"] {
            all.push(AvatarItem {
                id: format!("3d:{slug}"),
                label: friendly_label(slug),
                category: "3d",
            });
        }
    }
    if filter == "all" {
        all
    } else {
        all.into_iter().filter(|a| a.category == filter).collect()
    }
}

fn current_label(icon: &str) -> (String, &'static str) {
    if let Some(slug) = icon.strip_prefix("3d:") {
        return (friendly_label(slug), "3D");
    }
    if let Some((slug, _)) = avatar::picture(icon) {
        return (friendly_label(slug), "Animated");
    }
    (icon.to_owned(), "Icon")
}

pub fn view(ses: &OpenSession, bot: &Bot, draft: &BotDraft, theme: &Theme) -> El {
    let display_name = if draft.name.trim().is_empty() {
        bot.name.as_str()
    } else {
        draft.name.trim()
    };
    let (label, category) = current_label(&draft.icon);

    let preview = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::M)
        .center_y()
        .radius(radius::XL)
        .fill(theme.fg.alpha(0.03))
        .border(1.0, theme.hairline)
        .child(avatar::view(
            avatar::Face {
                name: display_name,
                icon: &draft.icon,
                color: &bot.color,
                mood: avatar::Mood::Idle,
                lively: false,
            },
            56.0,
            theme,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(
                    text(display_name.to_owned())
                        .font(theme.text(size::BODY, 600.0))
                        .color(theme.fg)
                        .truncate(),
                )
                .child(
                    row()
                        .gap(space::S)
                        .center_y()
                        .child(
                            text(label)
                                .font(theme.text(size::SMALL, 450.0))
                                .color(theme.muted)
                                .truncate(),
                        )
                        .child(kit::chip(theme, category)),
                ),
        );

    let filter = ses.avatar_filter;
    let total_animated = avatar::ROBOTS.len();
    let total_3d = if draft.personal { 3 } else { 0 };
    let mut filters = vec![
        ("all", format!("All ({})", total_animated + total_3d)),
        ("animated", format!("Characters ({total_animated})")),
    ];
    if draft.personal {
        filters.push(("3d", format!("3D ({total_3d})")));
    }
    let mut filter_row = row().gap(space::XS).flex_wrap().center_y().grow(1.0);
    for (id, title) in filters {
        let active = filter == id;
        let btn = focusable(row(), theme)
            .key(format!("prefs-avatar-filter-{id}"))
            .h(28.0)
            .px(space::M)
            .radius(radius::PILL)
            .center()
            .role("tab")
            .label(title.clone())
            .fill(if active {
                theme.accent.alpha(0.16)
            } else {
                theme.fg.alpha(0.04)
            })
            .border(
                1.0,
                if active {
                    theme.accent.alpha(0.5)
                } else {
                    theme.hairline
                },
            )
            .hover_fill(theme.fg.alpha(0.08))
            .on_press(move |s: &mut State| {
                s.preferences.session.as_mut().unwrap().avatar_filter = id
            })
            .child(
                text(title)
                    .font(theme.text(size::SMALL, if active { 600.0 } else { 500.0 }))
                    .color(if active { theme.accent } else { theme.muted }),
            );
        filter_row = filter_row.child(btn);
    }

    let pool = items(draft.personal, filter);
    let pool_ids: Vec<String> = pool.iter().map(|a| a.id.clone()).collect();
    let shuffle = kit::small_button(
        theme,
        "prefs-avatar-shuffle",
        Some(&icons::SHUFFLE),
        "Shuffle",
        Look::Quiet,
        move |s: &mut State| {
            if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft)
                && !pool_ids.is_empty()
            {
                let cur = pool_ids.iter().position(|id| id == &d.icon).unwrap_or(0);
                let next = (cur + 7) % pool_ids.len();
                d.icon = pool_ids[next].clone();
            }
        },
    )
    .h(28.0);

    let toolbar = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(filter_row)
        .child(shuffle);

    let mut grid = row().w_full().gap(space::S).flex_wrap();
    for item in pool {
        let selected = item.id == draft.icon;
        let pick_id = item.id.clone();
        let tile = focusable(col(), theme)
            .key(format!("prefs-avatar-{}", item.id))
            .min_w(88.0)
            .grow(1.0)
            .h(92.0)
            .padding(space::XS + 2.0)
            .gap(space::XS)
            .center()
            .radius(radius::L)
            .fill(if selected {
                theme.accent.alpha(0.12)
            } else {
                theme.fg.alpha(0.025)
            })
            .border(
                if selected { 1.5 } else { 1.0 },
                if selected {
                    theme.accent
                } else {
                    theme.hairline
                },
            )
            .hover_fill(theme.fg.alpha(0.06))
            .hover_group()
            .role("option")
            .label(item.label.clone())
            .on_press(move |s: &mut State| {
                if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                    d.icon = pick_id.clone();
                }
            })
            .child(avatar::picker_view(
                avatar::Face {
                    name: &item.label,
                    icon: &item.id,
                    color: &bot.color,
                    mood: avatar::Mood::Idle,
                    lively: false,
                },
                50.0,
                selected,
                theme,
            ))
            .child(
                text(item.label)
                    .font(theme.text(size::TINY - 0.5, if selected { 600.0 } else { 450.0 }))
                    .color(if selected { theme.fg } else { theme.muted })
                    .max_w(82.0)
                    .truncate(),
            );
        grid = grid.child(tile);
    }

    col()
        .w_full()
        .gap(space::L)
        .child(kit::section_header(
            theme,
            "Avatar",
            Some("Choose how this bot appears in the sidebar and chat."),
        ))
        .child(preview)
        .child(toolbar)
        .child(grid)
}
