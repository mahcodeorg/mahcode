//! Every kit component in its states, on made-up data (`--gallery`). It uses nothing but the
//! kit, which is the proof that the parts stand alone.

use std::collections::HashSet;

use rune::{Cx, El, ScrollSpec, TextEdit, Tx, col, row, text};

use super::kit::{self, Card, Disclosure, Prose, Theme, Tone, avatar, icons, size, space};

pub mod diffs;
mod diffs_samples;
pub mod motion;
mod panels;
mod picks;
mod settings;
mod sidebar;
use picks::Picks;

/// Which of the openable samples are open.
#[derive(Default)]
pub struct Gallery {
    open: HashSet<&'static str>,
    draft: TextEdit,
    filled: TextEdit,
    focused: bool,
    filter: TextEdit,
    picks: Picks,
    settings: settings::SettingsSamples,
    pub motion_slide_open: bool,
    pub motion_stage_index: usize,
    pub diffs: diffs::DiffsSamples,
}

impl Gallery {
    pub fn new() -> Gallery {
        Gallery {
            filled: TextEdit::new(
                "Water the ferns on Monday.\nThen repot the basil\nand tell me what is left.",
            ),
            motion_slide_open: true,
            ..Gallery::default()
        }
    }
}

/// The composer as it is at rest, with text in it and while the bot works.
fn composers(g: &Gallery, theme: &Theme) -> Vec<El> {
    let field = |key: &'static str, value: &TextEdit, edit: fn(&mut Gallery) -> &mut TextEdit| {
        kit::field(
            theme,
            kit::Field {
                key,
                value,
                placeholder: "Ask Mahcode",
                edit,
                submit: |_, _| {},
                changed: |_, _| {},
            },
        )
    };
    let leading = || {
        vec![
            kit::model_label(
                theme,
                None,
                "Nova Large",
                Some("Medium"),
                None::<fn(&mut Gallery)>,
            ),
            kit::branch_button(
                theme,
                "main",
                false,
                "Branch: main",
                false,
                |_: &mut Gallery| {},
            ),
        ]
    };
    let on_focus: fn(&mut Gallery, bool, &mut Tx) = |g, focused, _| g.focused = focused;
    vec![
        kit::panel(
            theme,
            g.focused,
            on_focus,
            field("g-field", &g.draft, |g| &mut g.draft),
            leading(),
            kit::send_button(theme, false, |_: &mut Gallery| {}),
        ),
        kit::panel(
            theme,
            true,
            |_: &mut Gallery, _, _| {},
            field("g-filled", &g.filled, |g| &mut g.filled),
            vec![kit::model_label(
                theme,
                None,
                "Nova Small",
                None,
                Some(|_: &mut Gallery| {}),
            )],
            kit::send_button(theme, true, |_: &mut Gallery| {}),
        ),
        line(vec![
            kit::stop_button(theme, false, |_: &mut Gallery| {}),
            kit::stop_button(theme, true, |_: &mut Gallery| {}),
        ]),
    ]
}

/// What a live chat says about itself.
fn live(theme: &Theme) -> Vec<El> {
    let choices = ["The blue one".to_owned(), "The big one".to_owned()];
    vec![
        line(vec![
            kit::banner(theme, "g-offline", Tone::Warn, "Offline, reconnecting."),
            kit::banner(theme, "g-failed", Tone::Danger, "The turn failed."),
            kit::jump_button(theme, "New messages", |_: &mut Gallery| {}),
        ]),
        kit::ask_card(
            theme,
            "Question",
            "Which pot should the fern go in?",
            &choices,
            "Answer it in the web app for now.",
        ),
        kit::delivery_line(theme, Tone::Neutral, "Sending…", Vec::new()),
        kit::delivery_line(
            theme,
            Tone::Danger,
            "Not sent. The connection dropped.",
            vec![
                kit::link_button(theme, "g-retry", "Retry", |_: &mut Gallery| {}),
                kit::link_button(theme, "g-edit", "Edit", |_: &mut Gallery| {}),
            ],
        ),
    ]
}

fn toggle(key: &'static str) -> impl Fn(&mut Gallery, &mut Tx) + Clone + 'static {
    move |g: &mut Gallery, _: &mut Tx| {
        if !g.open.remove(key) {
            g.open.insert(key);
        }
    }
}

fn section(theme: &Theme, title: &str, items: Vec<El>) -> El {
    let mut out = col().w_full().gap(space::M).child(
        text(title.to_owned())
            .font(theme.text(size::UI, 650.0))
            .color(theme.faint),
    );
    for item in items {
        out = out.child(item);
    }
    out
}

fn line(items: Vec<El>) -> El {
    let mut out = row().w_full().flex_wrap().gap(space::S).center_y();
    for item in items {
        out = out.child(item);
    }
    out
}

const TONES: [(Tone, &str); 9] = [
    (Tone::Accent, "accent"),
    (Tone::Unread, "unread"),
    (Tone::Worker, "worker"),
    (Tone::Warn, "warn"),
    (Tone::Success, "success"),
    (Tone::Danger, "danger"),
    (Tone::Attention, "attention"),
    (Tone::Working, "working"),
    (Tone::Neutral, "neutral"),
];

const BODY: &str = "All checks pass on the branch. Nothing is pushed yet.\n\n\
**Behaviour change to look at:** queued messages now appear in the transcript, so the model \
sees them on its next turn.\n\n- One\n- Two\n- Three";

fn card(g: &Gallery, theme: &Theme, key: &'static str, washed: bool) -> El {
    let tone = if washed { Tone::Accent } else { Tone::Worker };
    let open = g.open.contains(key);
    let prose = Prose {
        card: true,
        breaks: false,
    };
    let body = kit::markdown::<Gallery>(theme, key, BODY, prose);
    let body = if open {
        body
    } else {
        kit::clamped(body, Card::surface(theme, tone, washed))
    };
    let mut card = Card::new()
        .lead(kit::badge(theme, tone, Some(&icons::BOT), "Badge"))
        .lead(kit::card_title(
            theme,
            "A title long enough that it has to give way on a narrow screen",
        ))
        .lead(kit::chip(theme, "08e3147e"))
        .trail(kit::status(theme, Tone::Success, "completed"))
        .trail(kit::stamp(theme, "20:55"))
        .body(body)
        .footer(kit::footer(
            theme,
            tone,
            &format!("more-{key}"),
            if open { "Collapse" } else { "Show full report" },
            open,
            toggle(key),
        ));
    if washed {
        card = card.washed();
    }
    card.build(theme, tone)
}

fn tool(
    g: &Gallery,
    theme: &Theme,
    key: &'static str,
    mark: (rune::Color, &str),
    brief: &str,
) -> El {
    let open = g.open.contains(key);
    Disclosure {
        key,
        mark,
        title: "shell",
        tag: "server",
        brief,
        trailing: Some("2.4 s".into()),
        open,
    }
    .build(
        theme,
        toggle(key),
        open.then(|| kit::code_block(theme, "Output", "line one\nline two", theme.muted)),
    )
}

pub fn view(g: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let mut theme_val = Theme::new(cx.env().system_dark);
    theme_val.avatar_motion =
        !cx.is_reduced_motion() && (cx.window_focused() || rune::is_headless());
    let theme = &theme_val;
    let badges = TONES
        .iter()
        .map(|(tone, name)| kit::badge(theme, *tone, Some(&icons::CLOCK), name))
        .collect();
    let states = TONES
        .iter()
        .map(|(tone, name)| kit::status(theme, *tone, name))
        .collect();
    let faces = [
        ("Ada", "avatar:201", "", avatar::Mood::Idle),
        ("Bo", "avatar:216", "", avatar::Mood::Thinking),
        ("Cy", "3d:miku", "", avatar::Mood::Happy),
        ("Dee", "icon:coffee", "amber", avatar::Mood::Idle),
        ("Eve", "icon:x", "emerald", avatar::Mood::Idle),
    ]
    .into_iter()
    .map(|(name, icon, color, mood)| {
        let face = avatar::Face {
            name,
            icon,
            color,
            mood,
            lively: false,
        };
        avatar::view(face, 40.0, theme)
    })
    .collect();
    let buttons = vec![
        kit::button(theme, "g-button", "Try again", |_: &mut Gallery| {}),
        kit::icon_button(theme, "g-open", &icons::OPEN, "Open", |_: &mut Gallery| {}),
        kit::icon_button(theme, "g-back", &icons::BACK, "Back", |_: &mut Gallery| {}),
        kit::chip(theme, "never-lose-a-queued-message-on-a-long-branch-name"),
        kit::dot(theme.unread, 8.0),
    ];
    let quiet = vec![
        kit::fold_line(
            theme,
            "g-worked",
            "Worked",
            theme.faint,
            g.open.contains("g-worked"),
            Some(toggle("g-worked")),
        ),
        kit::fold_line(
            theme,
            "g-working",
            "Working…",
            theme.working,
            true,
            None::<fn(&mut Gallery)>,
        ),
        kit::divider(
            theme,
            "g-divider",
            "Context compacted",
            false,
            Some(toggle("g-divider")),
        ),
        kit::meta_line(
            theme,
            &icons::CLOCK,
            "Waiting for the current step",
            theme.faint,
        ),
        kit::meta_line(theme, &icons::PLANE, "via Telegram", theme.faint),
        kit::progress(
            theme,
            "Summarizing the chat for the new model",
            "Reading the conversation · 24s",
            2,
            0,
        ),
    ];
    let tools = vec![
        tool(
            g,
            theme,
            "g-done",
            (theme.success, "Done"),
            "cargo test --workspace",
        ),
        tool(g, theme, "g-run", (theme.working, "Running"), "cargo build"),
        tool(
            g,
            theme,
            "g-fail",
            (theme.danger, "Failed"),
            "rm /nonexistent/file/with/a/very/long/path/that/must/be/cut",
        ),
    ];
    let cards = vec![
        card(g, theme, "g-card", false),
        card(g, theme, "g-washed", true),
    ];
    let page = col()
        .w_full()
        .max_w(780.0)
        .px(space::XL)
        .py(space::XL)
        .gap(space::XXL)
        .child(section(theme, "Badges", vec![line(badges)]))
        .child(section(theme, "State words", vec![line(states)]))
        .child(section(theme, "Buttons, chips, dots", vec![line(buttons)]))
        .child(section(theme, "Avatars", vec![line(faces)]))
        .child(section(theme, "Composer", composers(g, theme)))
        .child(section(theme, "Live chat", live(theme)))
        .child(section(
            theme,
            "Menus and toasts",
            vec![line(vec![
                kit::menu_preview::<Gallery>(
                    theme,
                    "g-menu-preview",
                    200.0,
                    vec![
                        kit::MenuEntry::item(
                            "g-m-prefs",
                            "Preferences",
                            Some(&icons::SETTINGS),
                            |_, _| {},
                        ),
                        kit::MenuEntry::item(
                            "g-m-copy",
                            "Copy bot name",
                            Some(&icons::COPY),
                            |_, _| {},
                        ),
                        kit::MenuEntry::item(
                            "g-m-fork",
                            "Fork bot",
                            Some(&icons::GIT_FORK),
                            |_, _| {},
                        ),
                        kit::MenuEntry::Separator,
                        kit::MenuEntry::item(
                            "g-m-up",
                            "Move up",
                            Some(&icons::ARROW_UP),
                            |_, _| {},
                        )
                        .disabled(true),
                        kit::MenuEntry::item(
                            "g-m-down",
                            "Move down",
                            Some(&icons::ARROW_DOWN),
                            |_, _| {},
                        ),
                        kit::MenuEntry::Separator,
                        kit::MenuEntry::item(
                            "g-m-del",
                            "Delete bot",
                            Some(&icons::TRASH),
                            |_, _| {},
                        )
                        .danger(true),
                    ],
                ),
                col()
                    .gap(space::S)
                    .child(kit::toast(
                        theme,
                        "g-toast-info",
                        "Bot name copied",
                        kit::ToastTone::Info,
                        |_: &mut Gallery| {},
                    ))
                    .child(kit::toast(
                        theme,
                        "g-toast-error",
                        "Could not save the bot order: disk full",
                        kit::ToastTone::Error,
                        |_: &mut Gallery| {},
                    )),
            ])],
        ))
        .child(section(theme, "Model picker", picks::parts(g, theme)))
        .child(section(theme, "Quiet lines and progress", quiet))
        .child(motion::view(g, theme, cx.is_reduced_motion()))
        .child(section(theme, "Disclosure rows", tools))
        .child(section(theme, "Cards", cards))
        .child(section(
            theme,
            "Empty state",
            vec![col().w_full().h(120.0).child(kit::centered_note(
                theme,
                "No messages yet",
                "Whatever you say shows up here.",
            ))],
        ))
        .child(panels::view(g, theme))
        .child(settings::view(g, theme))
        .child(sidebar::view(g, theme))
        .child(diffs::view(g, theme));
    let (width, _) = cx.window_size();
    let root = col()
        .w_full()
        .h_full()
        .fill(theme.canvas)
        .child(
            col()
                .key("gallery")
                .w_full()
                .h_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .items_center()
                .child(page),
        )
        .children(panels::dialogs(g, theme))
        .children(settings::dialog(g, theme, width))
        .children(settings::select_menu(g, theme));
    picks::overlay(g, theme, root, cx)
}
