//! Step 3's page (`onboarding/BotStep.tsx`): name, avatar, purpose and where the bot works.

use rune::{El, TextEdit, col, row, text, text_input};

use crate::model::onboarding::draft::FolderKind;
use crate::model::onboarding::rules::{EXAMPLES, PERSONAL_EXAMPLES, folder_slug};
use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, avatar, focusable, icons};
use crate::ui::preferences::avatar::friendly_label;

use super::parts;

/// `MAX_BOT_NAME_CHARS` and the purpose box of the web.
const NAME_CHARS: usize = 48;
const PURPOSE_CHARS: usize = 160;
const SHOWN_AVATARS: usize = 6;

struct Line<'a> {
    key: &'a str,
    label: &'a str,
    value: &'a TextEdit,
    placeholder: &'a str,
    max: Option<usize>,
}

/// A 44 px input; Enter creates.
fn input(theme: &Theme, line: Line<'_>, edit: fn(&mut State) -> &mut TextEdit) -> El {
    let mut field = text_input(line.value, theme.text(15.0, 400.0))
        .key(line.key.to_owned())
        .placeholder(line.placeholder.to_owned(), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label(line.label.to_owned())
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .on_edit(edit)
        .on_input_change(|s: &mut State, _| s.setup_typed())
        .on_submit(|s: &mut State, _| s.setup_create());
    if let Some(max) = line.max {
        field = field.max_len(max);
    }
    row()
        .w_full()
        .min_w(0.0)
        .h(44.0)
        .px(12.0)
        .center_y()
        .radius(8.0)
        .fill(theme.panel)
        .border(
            1.0,
            if line.value.focused {
                theme.accent
            } else {
                theme.border
            },
        )
        .child(field)
}

fn title(theme: &Theme, words: &str) -> El {
    text(words.to_owned())
        .font(theme.text(14.0, 500.0))
        .color(theme.fg)
        .w_full()
}

fn labelled(theme: &Theme, words: &str, control: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(title(theme, words))
        .child(control)
}

fn avatars(s: &State, theme: &Theme) -> El {
    let o = &s.onboarding;
    let count = avatar::ROBOTS.len();
    // Six still pictures: the page at rest draws no frames.
    let mut still = theme.clone();
    still.avatar_motion = false;
    let mut line = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .center_y()
        .role("radiogroup")
        .label("Bot avatar");
    for i in 0..SHOWN_AVATARS.min(count) {
        let index = (o.avatars_from + i) % count;
        let icon = avatar::robot_icon(index);
        let name = friendly_label(avatar::ROBOTS[index].0);
        let checked = avatar::avatar_index(&o.draft.icon) == Some(index);
        let face = avatar::Face {
            name: &name,
            icon: &icon,
            color: "purple",
            mood: avatar::Mood::Idle,
            lively: false,
        };
        let picked = icon.clone();
        line = line.child(
            focusable(row(), theme)
                .key(format!("setup-avatar-{index}"))
                .size(52.0, 52.0)
                .shrink_by(0.0)
                .center()
                .radius(14.0)
                .border(
                    2.0,
                    if checked {
                        theme.accent
                    } else {
                        theme.accent.alpha(0.0)
                    },
                )
                .role("radio")
                .label(name.clone())
                .a11y_selected(checked)
                .on_press(move |s: &mut State| s.setup_set_icon(picked.clone()))
                .child(avatar::view(face, 44.0, &still)),
        );
    }
    line.child(parts::sized(
        theme,
        "setup-avatar-more",
        "More",
        parts::Kind::Ghost,
        false,
        44.0,
        Some(icons::view(&icons::SHUFFLE, 16.0, theme.muted)),
        move |s: &mut State| {
            s.onboarding.avatars_from = (s.onboarding.avatars_from + SHOWN_AVATARS) % count;
        },
    ))
}

fn examples(s: &State, theme: &Theme) -> El {
    let list = if s.onboarding.draft.personal {
        PERSONAL_EXAMPLES
    } else {
        EXAMPLES
    };
    let mut chips = row().w_full().gap(6.0).flex_wrap();
    for (i, example) in list.iter().enumerate() {
        let words: &'static str = example;
        chips = chips.child(
            focusable(row(), theme)
                .key(format!("setup-example-{i}"))
                .min_h(30.0)
                .min_w(0.0)
                .shrink_by(1.0)
                .px(10.0)
                .py(4.0)
                .center_y()
                .radius(15.0)
                .border(1.0, theme.border)
                .hover_fill(theme.raised)
                .role("button")
                .label(words.to_owned())
                .on_press(move |s: &mut State| s.setup_example(words))
                .child(
                    text(words.to_owned())
                        .font(theme.text(12.0, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .shrink_by(1.0)
                        .min_w(0.0),
                ),
        );
    }
    chips
}

fn radio(
    theme: &Theme,
    key: &str,
    label: &str,
    extra: Option<El>,
    checked: bool,
    kind: FolderKind,
) -> El {
    let dot = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .radius(8.0)
        .center()
        .border(1.0, if checked { theme.accent } else { theme.border })
        .children(checked.then(|| rune::el().size(8.0, 8.0).radius(4.0).fill(theme.accent)));
    let mut words = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .flex_wrap()
        .center_y()
        .child(
            text(label.to_owned())
                .font(theme.text(14.0, 400.0))
                .color(theme.fg),
        );
    words = words.children(extra);
    focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .min_h(30.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .role("radio")
        .label(label.to_owned())
        .a11y_selected(checked)
        .on_press(move |s: &mut State| s.setup_folder_kind(kind))
        .child(dot)
        .child(words)
}

/// The two places a project bot can work in.
fn folder(s: &State, theme: &Theme) -> El {
    let o = &s.onboarding;
    let windows = s.health.as_ref().is_some_and(|h| h.os == "windows");
    let base = if windows {
        "~\\mahcode-projects\\"
    } else {
        "~/mahcode-projects/"
    };
    let place = text(format!("{base}{}", folder_slug(&o.draft.name)))
        .font(theme.mono(12.0))
        .color(theme.muted)
        .wrap_anywhere()
        .min_w(0.0);
    let existing = o.draft.folder == FolderKind::Existing;
    let mut group = col()
        .w_full()
        .gap(4.0)
        .role("group")
        .label("Project folder")
        .child(title(theme, "Project folder"))
        .child(radio(
            theme,
            "setup-folder-new",
            "A new folder",
            Some(place),
            !existing,
            FolderKind::New,
        ))
        .child(radio(
            theme,
            "setup-folder-existing",
            "A folder I already have",
            None,
            existing,
            FolderKind::Existing,
        ));
    if existing {
        let path = input(
            theme,
            Line {
                key: "setup-path",
                label: "Folder path",
                value: &o.path,
                placeholder: if windows {
                    "~\\code\\my-app"
                } else {
                    "~/code/my-app"
                },
                max: None,
            },
            |s| &mut s.onboarding.path,
        );
        group = group.child(
            row()
                .key("setup-path-row")
                .w_full()
                .gap(8.0)
                .child(col().grow(1.0).min_w(0.0).child(path))
                .child(parts::sized(
                    theme,
                    "setup-browse",
                    "Browse",
                    parts::Kind::Secondary,
                    false,
                    44.0,
                    Some(icons::view(&icons::FOLDER_OPEN, 16.0, theme.fg)),
                    |s: &mut State| s.setup_browse(),
                )),
        );
        if let Some((words, bad)) = &o.folder_note {
            let tone = if *bad { Tone::Danger } else { Tone::Neutral };
            group = group.child(
                parts::note(theme, tone, words, 12.0)
                    .key("setup-folder-note")
                    .role("status"),
            );
        }
    }
    group
}

pub(super) fn view(s: &State, theme: &Theme, _narrow: bool) -> El {
    let o = &s.onboarding;
    let personal = o.draft.personal;
    let name = input(
        theme,
        Line {
            key: "setup-name",
            label: "Name your bot",
            value: &o.name,
            placeholder: if personal {
                "Sam’s assistant"
            } else {
                "Release manager"
            },
            max: Some(NAME_CHARS),
        },
        |s| &mut s.onboarding.name,
    );
    let purpose = input(
        theme,
        Line {
            key: "setup-purpose",
            label: "What should it do?",
            value: &o.purpose,
            placeholder: "One line is enough",
            max: Some(PURPOSE_CHARS),
        },
        |s| &mut s.onboarding.purpose,
    );
    let place = if personal {
        kit::markdown::<State>(
            theme,
            "setup-personal-note",
            "A personal bot helps you with things that aren’t one project. It gets its own folder in `mahcode-bots` in your home folder.",
            kit::Prose::default(),
        )
    } else {
        folder(s, theme)
    };
    col()
        .w_full()
        .gap(12.0)
        .child(labelled(theme, "Name your bot", name))
        .child(avatars(s, theme))
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(labelled(theme, "What should it do?", purpose))
                .child(examples(s, theme)),
        )
        .child(place)
}
