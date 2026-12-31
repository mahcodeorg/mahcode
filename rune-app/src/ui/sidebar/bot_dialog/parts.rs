//! The dialog's larger fields: avatars, the two model fields, the folder and the permissions.

use rune::{Cursor, El, Key, ScrollSpec, col, el, row, text};

use super::super::super::State;
use super::super::super::kit::{self, Look, Theme, avatar, icons, radius, size, space};
use super::view::{boxed, group, help, input, label};
use super::{
    AUTO_COMPACT_MAX, AUTO_COMPACT_MIN, AUTO_COMPACT_STEP, AvatarTab, BotDialog, GENERAL,
    MODEL_KEY, PRIVATE, Picking, UTILITY_MODEL_KEY, format_tokens, is_free_model, records_text,
    snap_tokens,
};
use crate::model::overview::types::UtilityModels;
use crate::model::picker::base_id;
use crate::model::types::Model;

const SLIDER_WIDTH: f32 = 240.0;
const CARD_MIN: f32 = 224.0;
const COMMANDS_NOTE: &str = "With commands allowed, the file limits cannot hold.";
const LOCK_HELP: &str = "It reaches only its own folder and the ones you allow, whoever asks. Only you can change that.";
const UNLOCK_WARNING: &str = "Unlocked, this bot can read and change any file you can. Anyone who can message it can ask it to.";
const FREE_PRIVATE_WARNING: &str = "This is a free model reached through a gateway and may record text. Check its terms, or choose another for Private.";

/// One avatar the picker offers: its stored icon value and name.
struct Choice {
    icon: String,
    name: String,
}

fn title_case(slug: &str) -> String {
    slug.split('-')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn choices(tab: AvatarTab, personal: bool) -> Vec<Choice> {
    let mut out = Vec::new();
    if personal && matches!(tab, AvatarTab::All | AvatarTab::Characters) {
        out.extend(avatar::CHARACTERS.iter().map(|(slug, _)| Choice {
            icon: format!("3d:{slug}"),
            name: title_case(slug),
        }));
    }
    for (index, (slug, _)) in avatar::ROBOTS.iter().enumerate() {
        let shown = match tab {
            AvatarTab::All => true,
            AvatarTab::Robots => !avatar::is_animal(slug),
            AvatarTab::Animals => avatar::is_animal(slug),
            AvatarTab::Characters => false,
        };
        if shown {
            out.push(Choice {
                icon: avatar::robot_icon(index),
                name: title_case(slug),
            });
        }
    }
    out
}

fn pick_random(s: &mut State) {
    let Some(form) = &mut s.sidebar.bot_dialog else {
        return;
    };
    let pool = choices(form.avatar_tab, form.personal);
    if pool.is_empty() {
        return;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut at = (nanos % pool.len() as u128) as usize;
    if pool[at].icon == form.icon && pool.len() > 1 {
        at = (at + 1) % pool.len();
    }
    form.icon = pool[at].icon.clone();
}

pub(super) fn avatars(theme: &Theme, form: &BotDialog) -> El {
    let mut tabs = vec![
        (AvatarTab::All, "All", "fork-tab-all"),
        (AvatarTab::Robots, "Robots", "fork-tab-robots"),
        (AvatarTab::Animals, "Animals", "fork-tab-animals"),
    ];
    if form.personal {
        tabs.push((AvatarTab::Characters, "3D", "fork-tab-3d"));
    }
    let mut bar = row().w_full().flex_wrap().gap(space::XS).center_y();
    for (tab, name, key) in tabs {
        let count = choices(tab, form.personal).len();
        bar = bar.child(kit::small_button(
            theme,
            key,
            None,
            &format!("{name} {count}"),
            if form.avatar_tab == tab {
                Look::Accent
            } else {
                Look::Quiet
            },
            move |s: &mut State| {
                if let Some(form) = &mut s.sidebar.bot_dialog {
                    form.avatar_tab = tab;
                }
            },
        ));
    }
    let mut random = kit::small_button(
        theme,
        "fork-random",
        None,
        "Random",
        Look::Quiet,
        pick_random,
    );
    if form.pending {
        random = random.disabled(true).opacity(0.5);
    }
    bar = bar.child(row().grow(1.0)).child(random);

    let mut grid = row()
        .w_full()
        .flex_wrap()
        .gap(space::XS)
        .padding(space::S)
        .role("radiogroup")
        .label("Bot avatar");
    for choice in choices(form.avatar_tab, form.personal) {
        let active = form.icon == choice.icon;
        let mut tile = kit::focusable(row(), theme)
            .key(format!("fork-avatar-{}", choice.icon))
            .size(46.0, 46.0)
            .shrink_by(0.0)
            .center()
            .radius(14.0)
            .border(2.0, theme.accent.alpha(if active { 1.0 } else { 0.0 }))
            .role("radio")
            .label(choice.name.clone())
            .help(choice.name.clone())
            .cursor(Cursor::Pointer)
            .hover_fill(theme.hover)
            .hover_group()
            .child(avatar::picker_view(
                avatar::Face {
                    name: &choice.name,
                    icon: &choice.icon,
                    color: &form.color,
                    mood: avatar::Mood::Idle,
                    lively: false,
                },
                38.0,
                active,
                theme,
            ));
        if active {
            tile = tile.fill(theme.accent.alpha(0.12));
        }
        if !form.pending {
            let icon = choice.icon;
            tile = tile.on_press(move |s: &mut State| {
                if let Some(form) = &mut s.sidebar.bot_dialog {
                    form.icon = icon.clone();
                }
            });
        }
        grid = grid.child(tile);
    }
    let pool = theme.kit.scroll_bar(
        col()
            .key("fork-avatar-grid")
            .w_full()
            .max_h(168.0)
            .min_h(0.0)
            .radius(radius::L)
            .fill(theme.canvas.alpha(0.55))
            .border(1.0, theme.border.alpha(0.75))
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(grid),
    );
    group(theme, "Avatar", None).child(bar).child(pool)
}

/// A button that stands for a model choice and opens the picker.
fn model_button(theme: &Theme, key: &str, words: &str, set: bool, disabled: bool) -> El {
    let mut button = kit::focusable(row(), theme)
        .key(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .h(32.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .role("button")
        .label(format!("Model: {words}"))
        .cursor(Cursor::Pointer)
        .hover_fill(theme.hover)
        .child(
            text(words.to_owned())
                .font(theme.text(size::UI, 500.0))
                .color(if set { theme.fg } else { theme.muted })
                .truncate()
                .grow(1.0)
                .w(0.0),
        )
        .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.faint));
    if disabled {
        button = button.disabled(true).opacity(0.6);
    }
    button
}

fn threshold(theme: &Theme, form: &BotDialog) -> El {
    let value = form.auto_compact_tokens;
    let snapped = snap_tokens(value);
    let stops = ((AUTO_COMPACT_MAX - AUTO_COMPACT_MIN) / AUTO_COMPACT_STEP) as usize + 1;
    let at = ((snapped - AUTO_COMPACT_MIN) / AUTO_COMPACT_STEP) as usize;
    let mut shown = format!("{} tokens", format_tokens(value));
    if value != snapped {
        shown.push_str(&format!(" (slider: {})", format_tokens(snapped)));
    }
    let set = |s: &mut State, stop: usize| {
        if let Some(form) = s.sidebar.bot_dialog.as_mut().filter(|f| !f.pending) {
            let tokens = AUTO_COMPACT_MIN + AUTO_COMPACT_STEP * stop.min(stops_last()) as u64;
            // A press on the stop already shown is not a choice.
            form.threshold_moved |= tokens != snap_tokens(form.auto_compact_tokens);
            form.auto_compact_tokens = tokens;
        }
    };
    let slider = kit::focusable(row(), theme)
        .key("fork-compact")
        .radius(radius::PILL)
        // Not a key layer: that would hold Tab here and take the arrows from the text fields.
        .on_key(move |s: &mut State, event, _| {
            let next = match event.key {
                Key::Left | Key::Down => at.saturating_sub(1),
                Key::Right | Key::Up => at + 1,
                Key::Home => 0,
                Key::End => stops - 1,
                _ => return false,
            };
            set(s, next);
            true
        })
        .child(kit::step_slider(
            theme,
            "fork-compact-slider",
            SLIDER_WIDTH,
            stops,
            Some(at),
            "Auto-compact threshold",
            move |s: &mut State, stop, _| set(s, stop),
        ));
    let ends = row()
        .w(SLIDER_WIDTH)
        .child(end(theme, AUTO_COMPACT_MIN))
        .child(row().grow(1.0))
        .child(end(theme, AUTO_COMPACT_MAX));
    col()
        .gap(space::XS)
        .child(label(theme, "Auto-compact threshold", Some(&shown)))
        .child(slider)
        .child(ends)
}

fn end(theme: &Theme, tokens: u64) -> El {
    text(format_tokens(tokens))
        .font(theme.text(size::MICRO, 400.0))
        .color(theme.faint)
}

/// A model's name as the picker shows it, or the id of one the daemon does not list.
fn model_name(id: &str, models: &[Model]) -> String {
    let base = base_id(id);
    models
        .iter()
        .find(|m| base_id(&m.id) == base)
        .map(|m| m.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id.to_owned())
}

fn stops_last() -> usize {
    ((AUTO_COMPACT_MAX - AUTO_COMPACT_MIN) / AUTO_COMPACT_STEP) as usize
}

pub(super) fn model_and_threshold(s: &State, theme: &Theme, form: &BotDialog) -> El {
    let set = !form.model.is_empty();
    let words = if set {
        model_name(&form.model, &s.models)
    } else {
        "Default model".to_owned()
    };
    let mut choose = row().w_full().gap(space::XS).center_y().child(
        model_button(theme, MODEL_KEY, &words, set, form.pending)
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.pick_dialog_model(Picking::Model, tx)),
    );
    if set && !form.pending {
        choose = choose.child(kit::small_button(
            theme,
            "fork-model-clear",
            None,
            "Clear",
            Look::Quiet,
            |s: &mut State| s.clear_dialog_model(),
        ));
    }
    row()
        .w_full()
        .gap(space::L)
        .flex_wrap()
        .child(
            col()
                .grow(1.0)
                .w(200.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(label(theme, "Model", None))
                .child(choose)
                .child(help(theme, "Leave unset to use the default model.")),
        )
        .child(threshold(theme, form))
}

/// What the section would use: its model, the default model, or nothing.
fn section_model(s: &State, section: &str, saved: &UtilityModels) -> String {
    let private = section == PRIVATE;
    match if private {
        &saved.private
    } else {
        &saved.general
    } {
        Some(id) => model_name(id, &s.models),
        None if !private && !saved.general_off => "your default model".to_owned(),
        None => "not set".to_owned(),
    }
}

fn warning(theme: &Theme, words: &str) -> El {
    text(words.to_owned())
        .font(theme.text(size::MICRO, 500.0))
        .color(theme.working)
        .wrap()
        .w_full()
}

/// The model of the selected section, and what to know about it.
fn own_model(
    s: &State,
    theme: &Theme,
    form: &BotDialog,
    section: &str,
    saved: &UtilityModels,
) -> El {
    let private = section == PRIVATE;
    let name = if private { "Private" } else { "General" };
    let own = form.own_model();
    let section_id = if private {
        saved.private.as_deref()
    } else {
        saved.general.as_deref()
    };
    let used = own.or(section_id);
    let unset = section_id.is_none() && (private || saved.general_off);
    let words = match own {
        Some(id) => model_name(id, &s.models),
        None => format!("Default: {}", section_model(s, section, saved)),
    };
    let mut choose = row().w_full().gap(space::XS).center_y().child(
        model_button(
            theme,
            UTILITY_MODEL_KEY,
            &words,
            own.is_some(),
            form.pending,
        )
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.pick_dialog_model(Picking::Utility, tx)),
    );
    if own.is_some() && !form.pending {
        choose = choose.child(kit::small_button(
            theme,
            "fork-utility-default",
            None,
            "Use default",
            Look::Quiet,
            |s: &mut State| {
                if let Some(form) = &mut s.sidebar.bot_dialog {
                    form.picked_own = Some(None);
                }
            },
        ));
    }
    let mut out = col()
        .w_full()
        .px(space::M)
        .pb(space::M)
        .gap(space::XS)
        .child(choose);
    if own.is_some() {
        let tail = if unset {
            "; none is set, so they wait"
        } else {
            ""
        };
        out = out.child(help(
            theme,
            &format!("For notes and shortening only. Handoffs and combining use the {name} model from Settings{tail}."),
        ));
    }
    if private && own.is_some_and(records_text) {
        out = out.child(warning(
            theme,
            "This model records what it is sent. Choose another for a Private bot.",
        ));
    }
    if private && used.is_some_and(|m| is_free_model(m) && !records_text(m)) {
        out = out.child(warning(theme, FREE_PRIVATE_WARNING));
    }
    if unset && own.is_none() {
        out = out.child(warning(
            theme,
            &format!("No {name} utility model is set, so this bot\u{2019}s notes and shortening wait. Choose one in Settings in the web app."),
        ));
    }
    out
}

/// The General and Private cards; nothing until the utility models are read.
pub(super) fn utility(s: &State, theme: &Theme, form: &BotDialog) -> Option<El> {
    let saved = s.overview.store.utility().data?;
    let selected = form.section(Some(saved));
    let mut cards = row().w_full().flex_wrap().gap(space::S).items_start();
    for (section, name, words) in [
        (
            GENERAL,
            "General",
            "Everyday work. Fine if the provider keeps the text.",
        ),
        (
            PRIVATE,
            "Private",
            "Text you don\u{2019}t want recorded or trained on. Never uses General.",
        ),
    ] {
        let active = selected == section;
        let mut dot = row()
            .size(16.0, 16.0)
            .shrink_by(0.0)
            .radius(8.0)
            .center()
            .border(1.4, if active { theme.accent } else { theme.border });
        if active {
            dot = dot.child(el().size(8.0, 8.0).radius(4.0).fill(theme.accent));
        }
        let mut head = kit::focusable(row(), theme)
            .key(format!("fork-utility-{section}"))
            .w_full()
            .padding(space::M)
            .gap(space::M)
            .radius(radius::L)
            .role("radio")
            .label(name)
            .cursor(Cursor::Pointer)
            .child(
                col()
                    .grow(1.0)
                    .w(0.0)
                    .gap(1.0)
                    .child(
                        text(name)
                            .font(theme.text(size::SMALL, 650.0))
                            .color(theme.fg),
                    )
                    .child(help(theme, words)),
            )
            .child(dot);
        if !form.pending {
            head = head.on_press(move |s: &mut State| {
                if let Some(form) = &mut s.sidebar.bot_dialog {
                    form.pick_section(section);
                }
            });
        }
        let mut card = col()
            .grow(1.0)
            // The web's 14rem: a narrower dialog stacks the two cards.
            .w(220.0)
            .min_w(CARD_MIN)
            .radius(radius::L)
            .border(
                1.0,
                if active {
                    theme.accent
                } else {
                    theme.border.alpha(0.75)
                },
            )
            .child(head);
        if active {
            card = card
                .fill(theme.accent.alpha(0.07))
                .child(own_model(s, theme, form, section, saved));
        }
        cards = cards.child(card);
    }
    Some(group(theme, "Utility model", None).child(cards).child(help(
        theme,
        "Does this bot\u{2019}s background work: shortening, notes, handoffs.",
    )))
}

fn radio_row(theme: &Theme, key: &str, words: &str, active: bool, existing: bool, off: bool) -> El {
    let mut dot = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .radius(8.0)
        .center()
        .border(1.4, if active { theme.accent } else { theme.border });
    if active {
        dot = dot.child(el().size(8.0, 8.0).radius(4.0).fill(theme.accent));
    }
    let mut r = kit::focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .py(space::XS)
        .gap(space::M)
        .center_y()
        .radius(radius::S)
        .role("radio")
        .label(words.to_owned())
        .cursor(Cursor::Pointer)
        .child(dot)
        .child(
            text(words.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg)
                .wrap()
                .grow(1.0)
                .w(0.0),
        );
    if !off {
        r = r.on_press(move |s: &mut State| {
            if let Some(form) = &mut s.sidebar.bot_dialog
                && form.folder.is_some() != existing
            {
                form.folder = existing.then(Default::default);
            }
        });
    }
    r
}

/// The path shown as an example fits the computer running mahcode (`exampleFolder`).
fn example_folder(s: &State, form: &BotDialog) -> &'static str {
    // A fork shows the plain one, as the web's does.
    let health = s.health.as_ref().filter(|_| !form.forking());
    match health.map(|h| h.os.as_str()) {
        Some("windows") => "C:\\Users\\me\\Documents\\family",
        Some("macos") => "/Users/me/Documents/family",
        _ => "/home/me/Documents/family",
    }
}

pub(super) fn folder(s: &State, theme: &Theme, form: &BotDialog) -> El {
    let mut out = group(theme, "Folder", None)
        .child(radio_row(
            theme,
            "fork-folder-new",
            "Make a new folder in mahcode-bots in your home folder",
            form.folder.is_none(),
            false,
            form.pending,
        ))
        .child(radio_row(
            theme,
            "fork-folder-existing",
            "Use an existing folder",
            form.folder.is_some(),
            true,
            form.pending,
        ));
    if let Some(path) = &form.folder {
        out = out.child(
            input(
                theme,
                "fork-folder-input",
                "Existing folder path",
                path,
                example_folder(s, form),
                form.pending,
                |s| {
                    s.sidebar
                        .bot_dialog
                        .as_mut()
                        .and_then(|f| f.folder.as_mut())
                        .expect("folder field shown")
                },
            )
            .single_line()
            .on_submit(|s: &mut State, _| s.submit_bot_dialog()),
        );
    }
    out
}

/// What one permission row says and how its switch stands.
struct Switch<'a> {
    key: &'a str,
    title: &'a str,
    words: &'a str,
    warnings: &'a [&'a str],
    on: bool,
    disabled: bool,
}

/// One permission: its words, any warnings and its switch.
fn switch_row(theme: &Theme, switch: Switch<'_>, press: impl Fn(&mut State) + 'static) -> El {
    let Switch {
        key,
        title,
        words,
        warnings,
        on,
        disabled,
    } = switch;
    let mut names = col()
        .grow(1.0)
        .w(0.0)
        .gap(1.0)
        .child(
            text(title.to_owned())
                .font(theme.text(size::SMALL, 600.0))
                .color(theme.fg)
                .wrap()
                .w_full(),
        )
        .child(help(theme, words));
    for w in warnings {
        names = names.child(warning(theme, w));
    }
    let mut r = kit::focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .center_y()
        .role("switch")
        .label(title.to_owned())
        .cursor(Cursor::Pointer)
        .hover_fill(theme.hover)
        .child(names)
        .child(kit::switch_mark(theme, on));
    if disabled {
        r = r.disabled(true).opacity(0.55);
    } else {
        r = r.on_press(press);
    }
    r
}

fn unlock_question(theme: &Theme) -> El {
    let answer = |unlock: bool| {
        move |s: &mut State| {
            if let Some(form) = &mut s.sidebar.bot_dialog {
                form.asking_unlock = false;
                if unlock {
                    form.toggle_permission("files_elsewhere", true);
                }
            }
        }
    };
    col()
        .key("fork-unlock-question")
        .w_full()
        .padding(space::M)
        .gap(space::S)
        .fill(theme.working.alpha(0.08))
        .role("alertdialog")
        .label("Unlock this bot")
        .child(warning(theme, UNLOCK_WARNING))
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(space::S)
                .child(kit::small_button(
                    theme,
                    "fork-keep-locked",
                    None,
                    "Keep it locked",
                    Look::Quiet,
                    answer(false),
                ))
                .child(kit::small_button(
                    theme,
                    "fork-unlock",
                    None,
                    "Unlock",
                    Look::Danger,
                    answer(true),
                )),
        )
}

pub(super) fn permissions(theme: &Theme, form: &BotDialog) -> El {
    let out = group(theme, "Permissions", None);
    if let Some(error) = &form.permissions_error {
        return out.child(warning(theme, error).color(theme.danger));
    }
    let value = form.switches();
    let is_on = |key: &str| value.get(key) == Some(&true);
    let locked = !(is_on("files") && is_on("files_elsewhere"));
    let mut rows = Vec::new();
    for item in &form.permissions {
        let blocked = item.requires.as_deref().is_some_and(|key| !is_on(key));
        let key = format!("fork-permission-{}", item.key);
        let id = item.key.clone();
        if item.key == "files_elsewhere" {
            let mut warnings = Vec::new();
            if !locked {
                warnings.push(UNLOCK_WARNING);
            }
            let note = if locked {
                &item.locked_note
            } else {
                &item.note
            };
            warnings.extend(note.as_deref());
            rows.push(switch_row(
                theme,
                Switch {
                    key: &key,
                    title: "Locked to its folder",
                    words: LOCK_HELP,
                    warnings: &warnings,
                    on: locked,
                    disabled: form.pending || blocked,
                },
                move |s: &mut State| {
                    let Some(form) = &mut s.sidebar.bot_dialog else {
                        return;
                    };
                    let v = form.switches();
                    let on = |k: &str| v.get(k) == Some(&true);
                    if on("files") && on("files_elsewhere") {
                        form.asking_unlock = false;
                        form.toggle_permission("files_elsewhere", false);
                    } else {
                        form.asking_unlock = true;
                    }
                },
            ));
            if form.asking_unlock && locked {
                rows.push(unlock_question(theme));
            }
            continue;
        }
        let on = is_on(&item.key) && !blocked;
        let waiting = locked && item.needs_unlock;
        let mut warnings = Vec::new();
        if item.key == "commands" && on && !locked {
            warnings.push(COMMANDS_NOTE);
        }
        if waiting {
            warnings.push("No effect while locked. Needs the lock off.");
        }
        let note = if locked {
            &item.locked_note
        } else {
            &item.note
        };
        warnings.extend(note.as_deref());
        rows.push(switch_row(
            theme,
            Switch {
                key: &key,
                title: &item.label,
                words: &item.help,
                warnings: &warnings,
                on,
                disabled: form.pending || blocked || waiting,
            },
            move |s: &mut State| {
                if let Some(form) = &mut s.sidebar.bot_dialog {
                    form.toggle_permission(&id, !on);
                }
            },
        ));
    }
    if rows.is_empty() {
        return out.child(kit::loading_line(
            theme,
            "bot-dialog-permissions-loading",
            "Loading permissions…",
            !theme.avatar_motion,
        ));
    }
    out.child(boxed(theme, rows))
}
