//! The dialog's frame and its fields, in the web dialog's order.

use rune::{Color, Cursor, El, ScrollSpec, TextEdit, col, el, row, text, text_input};

use super::super::super::State;
use super::super::super::kit::{self, Dialog, Look, Theme, avatar, icons, radius, size, space};
use super::{
    BotDialog, DIALOG_KEY, MAX_BELONGS_TO_CHARS, MAX_BOT_NAME_CHARS, MAX_DESCRIPTION_CHARS,
    clamp_chars, parts,
};

pub(super) const WIDTH: f32 = 600.0;

const COLORS: &[(&str, &str)] = &[
    ("purple", "Purple"),
    ("blue", "Blue"),
    ("emerald", "Emerald"),
    ("amber", "Amber"),
    ("rose", "Rose"),
    ("slate", "Slate"),
];

const CONTEXT_HELP: &str = "Keeps a short page of lasting facts for this bot. It is updated in the background once the chat has been quiet for 40 minutes, or shortly before a busy chat is compacted for its size.";

fn swatch_color(name: &str, dark: bool) -> Color {
    let (hue, chroma, light) = match name {
        "blue" => (255.0, 0.16, 0.60),
        "emerald" => (160.0, 0.15, 0.64),
        "amber" => (70.0, 0.16, 0.72),
        "rose" => (15.0, 0.18, 0.64),
        "slate" => (255.0, 0.03, 0.55),
        _ => (295.0, 0.18, 0.60),
    };
    rune::oklch(if dark { light } else { light - 0.05 }, chroma, hue)
}

pub(super) fn label(theme: &Theme, title: &str, hint: Option<&str>) -> El {
    let mut line = row().w_full().min_w(0.0).gap(space::XS).center_y().child(
        text(title.to_owned())
            .font(theme.text(size::TINY, 600.0))
            .color(theme.muted)
            .shrink_by(0.0),
    );
    if let Some(hint) = hint {
        line = line.child(
            text(hint.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .truncate()
                .min_w(0.0),
        );
    }
    line
}

pub(super) fn help(theme: &Theme, words: &str) -> El {
    text(words.to_owned())
        .font(theme.text(size::MICRO, 400.0))
        .color(theme.faint)
        .wrap()
        .w_full()
}

pub(super) fn group(theme: &Theme, title: &str, hint: Option<&str>) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(space::XS)
        .child(label(theme, title, hint))
}

/// A text box; Return in a one-line box submits the dialog, as in a web form.
pub(super) fn input(
    theme: &Theme,
    key: &str,
    name: &str,
    value: &TextEdit,
    placeholder: &str,
    disabled: bool,
    edit: fn(&mut State) -> &mut TextEdit,
) -> El {
    let mut input = text_input(value, theme.text(size::UI, 400.0))
        .key(key.to_owned())
        .label(name.to_owned())
        .w_full()
        .px(space::M)
        .py(space::S)
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .color(theme.fg)
        .caret_color(theme.accent)
        .focus_ring(1.5, -1.0, theme.accent)
        .placeholder(placeholder.to_owned(), theme.faint)
        .on_edit(edit);
    if disabled {
        input = input.disabled(true).opacity(0.6);
    }
    input
}

fn line(input: El) -> El {
    input
        .single_line()
        .on_submit(|s: &mut State, _| s.submit_bot_dialog())
}

fn check_row(
    theme: &Theme,
    key: &str,
    title: &str,
    words: &str,
    checked: bool,
    disabled: bool,
    toggle: fn(&mut BotDialog),
) -> El {
    let mut check = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .mt(1.0)
        .radius(5.0)
        .center()
        .border(1.2, if checked { theme.accent } else { theme.border });
    if checked {
        check = check
            .fill(theme.accent)
            .child(icons::view(&icons::TICK, 11.0, theme.accent_fg));
    }
    let mut r = kit::focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .role("checkbox")
        .label(title.to_owned())
        .cursor(Cursor::Pointer)
        .hover_fill(theme.hover)
        .child(check)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(title.to_owned())
                        .font(theme.text(size::SMALL, 600.0))
                        .color(theme.fg)
                        .wrap()
                        .w_full(),
                )
                .child(help(theme, words)),
        );
    if disabled {
        r = r.disabled(true).opacity(0.55);
    } else {
        r = r.on_press(move |s: &mut State| {
            if let Some(form) = &mut s.sidebar.bot_dialog {
                toggle(form);
            }
        });
    }
    r
}

/// The bordered box of switches, with rules between them.
pub(super) fn boxed(theme: &Theme, rows: Vec<El>) -> El {
    let mut out = col()
        .w_full()
        .radius(radius::L)
        .border(1.0, theme.border.alpha(0.75))
        .fill(theme.canvas.alpha(0.55))
        .clip_rounded(radius::L);
    for (i, item) in rows.into_iter().enumerate() {
        if i > 0 {
            out = out.child(el().w_full().h(1.0).fill(theme.border.alpha(0.6)));
        }
        out = out.child(item);
    }
    out
}

fn name_row(theme: &Theme, form: &BotDialog) -> El {
    let preview = avatar::view(
        avatar::Face {
            name: if form.name.text.is_empty() {
                "B"
            } else {
                &form.name.text
            },
            icon: &form.icon,
            color: &form.color,
            mood: avatar::Mood::Idle,
            lively: false,
        },
        60.0,
        theme,
    );
    let ring = swatch_color(&form.color, theme.dark);
    let name = line(input(
        theme,
        "fork-name-input",
        "Name",
        &form.name,
        if form.personal {
            "Sam\u{2019}s assistant"
        } else {
            "Release Manager"
        },
        form.pending,
        |s| &mut s.sidebar.bot_dialog.as_mut().expect("bot dialog open").name,
    ))
    .on_input_change(|s: &mut State, _| {
        if let Some(form) = &mut s.sidebar.bot_dialog {
            clamp_chars(&mut form.name, MAX_BOT_NAME_CHARS);
        }
    })
    .autofocus();
    row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(
            row()
                .size(68.0, 68.0)
                .shrink_by(0.0)
                .center()
                .radius(20.0)
                .border(2.0, ring)
                .fill(ring.alpha(0.10))
                .child(preview),
        )
        .child(group(theme, "Name", None).grow(1.0).w(0.0).child(name))
}

fn switches(theme: &Theme, form: &BotDialog) -> El {
    let mut rows = Vec::new();
    if form.quota_supported {
        rows.push(check_row(
            theme,
            "fork-quota-resume",
            "Proactive quota-reset reminder",
            "When 5h quota reaches 90% while this bot is running or waiting on active sessions or subagents, automatically schedule a one-time follow-up after the reset.",
            form.quota_resume_enabled,
            form.pending,
            |f| f.quota_resume_enabled = !f.quota_resume_enabled,
        ));
    }
    rows.push(check_row(
        theme,
        "fork-auto-compact-idle",
        "Auto-compact after 1 hour of inactivity",
        "Compacts once after 1h idle so an expired cache isn\u{2019}t reloaded in full; won\u{2019}t re-compact until a new message arrives.",
        form.auto_compact_on_idle,
        form.pending,
        |f| f.auto_compact_on_idle = !f.auto_compact_on_idle,
    ));
    rows.push(check_row(
        theme,
        "fork-keep-context",
        "Keep Bot Context",
        CONTEXT_HELP,
        form.keep_context,
        form.pending,
        |f| f.keep_context = !f.keep_context,
    ));
    boxed(theme, rows)
}

fn colors(theme: &Theme, form: &BotDialog) -> El {
    let mut swatches = row().w_full().flex_wrap().gap(space::S);
    for (slug, name) in COLORS {
        let active = form.color == *slug;
        let ink = swatch_color(slug, theme.dark);
        let mut dot = row()
            .size(20.0, 20.0)
            .radius(10.0)
            .center()
            .fill(ink)
            .child(el().size(0.0, 0.0));
        if active {
            dot = dot.child(icons::view(&icons::TICK, 12.0, Color::WHITE));
        }
        let mut swatch = kit::focusable(row(), theme)
            .key(format!("fork-color-{slug}"))
            .size(30.0, 30.0)
            .center()
            .radius(15.0)
            .border(2.0, if active { ink } else { ink.alpha(0.0) })
            .role("radio")
            .label((*name).to_owned())
            .help((*name).to_owned())
            .cursor(Cursor::Pointer)
            .child(dot);
        if !form.pending {
            let pick = (*slug).to_owned();
            swatch = swatch.on_press(move |s: &mut State| {
                if let Some(form) = &mut s.sidebar.bot_dialog {
                    form.color = pick.clone();
                }
            });
        }
        swatches = swatches.child(swatch);
    }
    group(theme, "Color", None).child(swatches)
}

fn instructions(theme: &Theme, form: &BotDialog) -> El {
    let field = input(
        theme,
        "fork-instructions-input",
        "Instructions",
        &form.instructions,
        if form.personal {
            "Help with homework, keep the shopping list, remind me about appointments."
        } else {
            "Track release readiness across workspaces, summarize PRs, and escalate blockers."
        },
        form.pending,
        |s| {
            &mut s
                .sidebar
                .bot_dialog
                .as_mut()
                .expect("bot dialog open")
                .instructions
        },
    )
    // Instructions are a text with lines of its own.
    .return_inserts_newline(true)
    .min_h(76.0)
    .max_h(180.0);
    group(theme, "Instructions", None)
        .child(field)
        .child(help(theme, "How the bot behaves. Included in its context."))
}

fn body(s: &State, theme: &Theme, form: &BotDialog) -> El {
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .px(space::L)
        .py(space::M)
        .gap(space::L)
        .child(name_row(theme, form).key("fork-sec-name"));
    if form.personal {
        let field = line(input(
            theme,
            "fork-belongs-to-input",
            "Who it belongs to",
            &form.belongs_to,
            "Dad, Mum, Polina\u{2026}",
            form.pending,
            |s| {
                &mut s
                    .sidebar
                    .bot_dialog
                    .as_mut()
                    .expect("bot dialog open")
                    .belongs_to
            },
        ))
        .on_input_change(|s: &mut State, _| {
            if let Some(form) = &mut s.sidebar.bot_dialog {
                clamp_chars(&mut form.belongs_to, MAX_BELONGS_TO_CHARS);
            }
        });
        body = body.child(
            group(theme, "Who it belongs to", Some("(optional)"))
                .key("fork-sec-belongs")
                .child(field)
                .child(help(
                    theme,
                    "Other personal bots use it to know whom to message.",
                )),
        );
    }
    body = body.child(switches(theme, form).key("fork-sec-switches"));
    let description = line(input(
        theme,
        "fork-description-input",
        "Description",
        &form.description,
        "What is this bot for?",
        form.pending,
        |s| {
            &mut s
                .sidebar
                .bot_dialog
                .as_mut()
                .expect("bot dialog open")
                .description
        },
    ))
    .on_input_change(|s: &mut State, _| {
        if let Some(form) = &mut s.sidebar.bot_dialog {
            clamp_chars(&mut form.description, MAX_DESCRIPTION_CHARS);
        }
    });
    body = body
        .child(
            group(theme, "Description", Some("(optional)"))
                .key("fork-sec-description")
                .child(description),
        )
        .child(parts::avatars(theme, form).key("fork-sec-avatar"))
        .child(colors(theme, form).key("fork-sec-color"))
        .child(instructions(theme, form).key("fork-sec-instructions"))
        .child(parts::model_and_threshold(s, theme, form).key("fork-sec-model"))
        .children(parts::utility(s, theme, form).map(|el| el.key("fork-sec-utility")));
    if form.personal {
        body = body
            .child(parts::folder(s, theme, form).key("fork-sec-folder"))
            .child(parts::permissions(theme, form).key("fork-sec-permissions"));
    }
    body
}

/// Cancel and submit, with what went wrong above them where it cannot scroll away.
fn footer(theme: &Theme, form: &BotDialog, reduced_motion: bool) -> El {
    let mut cancel = kit::small_button(
        theme,
        "fork-cancel",
        None,
        "Cancel",
        Look::Quiet,
        |s: &mut State| s.close_bot_dialog(),
    );
    if form.pending {
        cancel = cancel.disabled(true).opacity(0.5);
    }
    let (icon, words) = match (form.forking(), form.pending) {
        (true, true) => (Some(&icons::GIT_FORK), "Forking\u{2026}"),
        (true, false) => (Some(&icons::GIT_FORK), "Fork bot"),
        (false, _) => (None, "Create bot"),
    };
    let mut submit = kit::small_button(
        theme,
        "fork-submit",
        icon,
        words,
        Look::Accent,
        |s: &mut State| s.submit_bot_dialog(),
    );
    if !form.can_submit() {
        submit = submit.disabled(true).opacity(0.5);
    }
    let mut footer = col()
        .w_full()
        .shrink_by(0.0)
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.6));
    if let Some(error) = &form.error {
        footer = footer.child(
            row()
                .key("fork-error")
                .w_full()
                .px(space::M)
                .py(space::S)
                .gap(space::S)
                .center_y()
                .radius(radius::M)
                .fill(theme.danger.alpha(0.12))
                .border(1.0, theme.danger.alpha(0.4))
                .role("alert")
                .label(error.clone())
                .child(icons::view(&icons::ALERT, 13.0, theme.danger))
                .child(
                    text(error.clone())
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.danger)
                        .wrap()
                        .grow(1.0)
                        .w(0.0),
                ),
        );
    }
    let spinner = (form.pending && !form.forking()).then(|| {
        kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion).key("bot-dialog-spinner")
    });
    footer.child(
        row()
            .w_full()
            .gap(space::S)
            .justify_end()
            .center_y()
            .children(spinner)
            .child(cancel)
            .child(submit),
    )
}

pub fn dialog(s: &State, theme: &Theme, reduced_motion: bool) -> Option<El> {
    let form = s.sidebar.bot_dialog.as_ref()?;
    let scrolled = theme.kit.scroll_bar(
        col()
            .key("fork-body")
            .w_full()
            .min_h(0.0)
            .shrink_by(1.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.5))
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(body(s, theme, form)),
    );
    Some(kit::dialog(
        theme,
        Dialog {
            key: DIALOG_KEY,
            title: match (form.forking(), form.personal) {
                (true, true) => "Fork personal bot",
                (true, false) => "Fork bot",
                (false, true) => "New personal bot",
                (false, false) => "New bot",
            },
            subtitle: form.project_label.clone(),
            width: WIDTH,
            body: col().w_full().min_h(0.0).shrink_by(1.0).child(scrolled),
            footer: Some(footer(theme, form, reduced_motion)),
        },
        |s: &mut State| s.close_bot_dialog(),
    ))
}
