//! Shared floating popup view for `/` slash commands and `@` mentions.

use rune::{Align, Color, El, ScrollSpec, Shadow, Side, Tx, col, row, text};

use super::super::kit::{self, Theme, icons, radius, size, space};
use super::super::{State, composer};
use super::mentions::CatalogStatus;
use super::{LIST_KEY, MENU_KEY, commands, mentions};
use crate::model::commands::CommandSuggestion;
use crate::model::mentions::{Mention, MentionItem, MentionKind};

const MAX_HEIGHT: f32 = 320.0;

pub fn view(
    s: &State,
    theme: &Theme,
    box_width: f32,
    window_height: f32,
    narrow: bool,
) -> Option<El> {
    let (list_label, rows, footer_hint) = if commands::is_open(s) {
        let (matches, selected) = commands::matches_and_selected(s);
        let query = crate::model::commands::suggestion_query(&s.draft.text)
            .unwrap_or("")
            .to_owned();
        (
            "Slash commands",
            slash_rows(theme, &matches, selected, &query, narrow),
            (!narrow).then_some("↑↓ navigate · Tab complete · Enter run · Esc close"),
        )
    } else if mentions::is_open(s) {
        let (_, _, mention) = mentions::active_tokens(s)?;
        let (matches, selected) = mentions::matches_and_selected(s);
        (
            "Skills, agents, and files",
            mention_rows(s, theme, &mention, &matches, selected, narrow),
            (!narrow).then_some("↑↓ navigate · Enter/Tab insert · Esc close"),
        )
    } else {
        return None;
    };

    let avail =
        (window_height - theme.insets.top - theme.insets.bottom_or_keyboard() - 120.0).max(120.0);
    let max_h = MAX_HEIGHT.min(avail);
    let footer_h = if footer_hint.is_some() { 28.0 } else { 0.0 };
    let list_max_h = (max_h - footer_h - 2.0).max(60.0);

    let list = col()
        .key(LIST_KEY)
        .w_full()
        .max_h(list_max_h)
        .min_h(0.0)
        .padding(4.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .role("listbox")
        .label(list_label)
        .children(rows);

    let mut surface = col()
        .key(MENU_KEY)
        .w(box_width.max(200.0))
        .max_h(max_h)
        .min_h(0.0)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .radius(radius::XL)
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .child(list);

    if let Some(hint) = footer_hint {
        surface = surface.child(
            row()
                .w_full()
                .shrink_by(0.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .px(space::M)
                .py(6.0)
                .child(
                    text(hint)
                        .font(theme.text(11.0, 400.0))
                        .color(theme.faint)
                        .truncate(),
                ),
        );
    }

    Some(surface.preserve_focus_on_press(true).anchored_fit(
        composer::BOX,
        Side::Top,
        Align::Start,
        space::S,
    ))
}

fn slash_rows(
    theme: &Theme,
    matches: &[&'static CommandSuggestion],
    selected: usize,
    query: &str,
    narrow: bool,
) -> Vec<El> {
    if matches.is_empty() {
        return vec![empty_row(theme, "No matching command")];
    }

    matches
        .iter()
        .enumerate()
        .map(|(idx, &suggestion)| {
            let is_selected = idx == selected;
            let cmd_color = if is_selected { theme.accent } else { theme.fg };
            let bg = if is_selected {
                theme.accent.alpha(0.10)
            } else {
                Color::TRANSPARENT
            };
            let mut cmd_row = row().shrink_by(0.0).center_y().child(
                text(suggestion.command)
                    .font(theme.mono(13.0))
                    .color(cmd_color),
            );
            if suggestion.prefill_on_enter {
                cmd_row = cmd_row.child(text(" on|off").font(theme.mono(13.0)).color(theme.faint));
            }
            let query_owned = query.to_owned();
            let mut line = row()
                .key(commands::slash_row_key(suggestion.command))
                .w_full()
                .min_h(40.0)
                .px(space::M)
                .py(space::S)
                .gap(space::M)
                .radius(radius::M)
                .center_y()
                .fill(bg)
                .role("option")
                .a11y_selected(is_selected)
                .preserve_focus_on_press(true)
                .label(format!(
                    "{} — {}",
                    suggestion.command, suggestion.description
                ))
                .on_pointer_move(move |s: &mut State, p| {
                    let pos = [p.x, p.y];
                    if s.composer_menu.last_pointer == Some(pos) {
                        return;
                    }
                    s.composer_menu.last_pointer = Some(pos);
                    s.composer_menu.slash_selection.query = Some(query_owned.clone());
                    s.composer_menu.slash_selection.index = idx;
                })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    commands::accept_suggestion(s, suggestion, tx);
                })
                .child(cmd_row)
                .child(
                    text(suggestion.description)
                        .font(theme.text(13.0, 400.0))
                        .color(theme.muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                );
            if !narrow && !suggestion.aliases.is_empty() {
                line = line.child(
                    text(suggestion.aliases.join(" "))
                        .font(theme.mono(11.0))
                        .color(theme.faint)
                        .shrink_by(0.0),
                );
            }
            line
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MentionSection {
    Skill,
    Agent,
    Files,
}

impl MentionSection {
    fn of(kind: MentionKind) -> Self {
        match kind {
            MentionKind::Skill => Self::Skill,
            MentionKind::Agent => Self::Agent,
            MentionKind::File | MentionKind::Dir => Self::Files,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Skill => "SKILLS",
            Self::Agent => "AGENTS",
            Self::Files => "FILES",
        }
    }
}

fn split_display_path(path: &str, is_dir: bool) -> (&str, &str) {
    let trimmed = if is_dir {
        path.strip_suffix('/').unwrap_or(path)
    } else {
        path
    };
    match trimmed.rfind('/') {
        None => ("", path),
        Some(slash) => (&path[..=slash], &path[slash + 1..]),
    }
}

fn mention_rows(
    s: &State,
    theme: &Theme,
    mention: &Mention,
    matches: &[MentionItem],
    selected: usize,
    narrow: bool,
) -> Vec<El> {
    if matches.is_empty() {
        let msg = if let CatalogStatus::Error(err) = &s.composer_menu.mentions.catalog {
            err.as_str()
        } else if let Some(err) = s.composer_menu.mentions.file_error.as_deref() {
            err
        } else if matches!(s.composer_menu.mentions.catalog, CatalogStatus::Loading) {
            return vec![
                row()
                    .w_full()
                    .px(space::M)
                    .py(space::M)
                    .child(kit::loading_line(
                        theme,
                        "mention-skills-loading",
                        "Loading skills…",
                        !theme.avatar_motion,
                    )),
            ];
        } else {
            "No matching skill, agent, or file"
        };
        return vec![empty_row(theme, msg)];
    }

    let mut out = Vec::with_capacity(matches.len() + 3);
    for (idx, item) in matches.iter().enumerate() {
        let section = MentionSection::of(item.kind);
        let show_header = idx == 0 || MentionSection::of(matches[idx - 1].kind) != section;
        if show_header {
            out.push(
                row().w_full().px(space::M).pt(space::S).pb(4.0).child(
                    text(section.title())
                        .font(theme.text(11.0, 500.0))
                        .color(theme.faint),
                ),
            );
        }

        let is_selected = idx == selected;
        let icon = match item.kind {
            MentionKind::Skill => &icons::SPARKLES,
            MentionKind::Agent => &icons::BOT,
            MentionKind::Dir => &icons::FOLDER,
            MentionKind::File => &icons::FILE_TEXT,
        };
        let icon_color = if is_selected {
            theme.accent
        } else {
            theme.faint
        };
        let bg = if is_selected {
            theme.accent.alpha(0.10)
        } else {
            Color::TRANSPARENT
        };

        let sel_key = format!("{}:{}", mention.start, mention.query);
        let mut row_el = row()
            .key(mentions::mention_row_key(item))
            .w_full()
            .min_h(40.0)
            .px(space::M)
            .py(space::S)
            .gap(10.0)
            .radius(radius::M)
            .center_y()
            .fill(bg)
            .role("option")
            .a11y_selected(is_selected)
            .preserve_focus_on_press(true)
            .on_pointer_move(move |s: &mut State, p| {
                let pos = [p.x, p.y];
                if s.composer_menu.last_pointer == Some(pos) {
                    return;
                }
                s.composer_menu.last_pointer = Some(pos);
                s.composer_menu.mentions.selection_key = sel_key.clone();
                s.composer_menu.mentions.selection_index = idx;
            })
            .label(if item.description.is_empty() {
                item.name.clone()
            } else {
                format!("@{} — {}", item.name, item.description)
            })
            .on_press({
                let mention = mention.clone();
                let item = item.clone();
                move |s: &mut State, tx: &mut Tx| {
                    mentions::pick_item(s, &mention, &item, tx);
                }
            })
            .child(icons::view(icon, 14.0, icon_color).shrink_by(0.0));

        if section == MentionSection::Files {
            let (dir_part, base_name) =
                split_display_path(&item.name, item.kind == MentionKind::Dir);
            let mut path_row = row().grow(1.0).min_w(0.0).center_y();
            if !dir_part.is_empty() {
                path_row = path_row.child(
                    text(dir_part)
                        .font(theme.mono(13.0))
                        .color(theme.muted)
                        .truncate()
                        .min_w(0.0),
                );
            }
            let mut base = text(base_name)
                .font(theme.mono(13.0))
                .color(if is_selected { theme.accent } else { theme.fg });
            if dir_part.is_empty() {
                base = base.truncate().min_w(0.0);
            } else {
                base = base.shrink_by(0.0);
            }
            row_el = row_el.child(path_row.child(base));
        } else {
            row_el = row_el
                .child(
                    text(format!("@{}", item.name))
                        .font(theme.mono(13.0))
                        .color(if is_selected { theme.accent } else { theme.fg })
                        .shrink_by(0.0),
                )
                .child(
                    text(item.description.clone())
                        .font(theme.text(13.0, 400.0))
                        .color(theme.muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                );
            if !narrow && let Some(src) = item.source.and_then(|s| s.label()) {
                row_el = row_el.child(
                    text(src)
                        .font(theme.text(11.0, 400.0))
                        .color(theme.faint)
                        .shrink_by(0.0),
                );
            }
        }
        out.push(row_el);
    }
    out
}

fn empty_row(theme: &Theme, msg: &str) -> El {
    row().w_full().px(space::M).py(space::M).child(
        text(msg)
            .font(theme.text(size::UI, 400.0))
            .color(theme.muted)
            .wrap(),
    )
}
