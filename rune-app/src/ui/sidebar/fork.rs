//! Fork bot dialog matching `frontend/src/components/bots/CreateBotDialog.tsx` (fork mode) and
//! `POST /api/bots/{id}/fork`.

use rune::{Color, Cursor, El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};

use super::super::State;
use super::super::kit::{self, Dialog, Look, Theme, avatar, icons, radius, size, space};
use crate::model::api::ForkBotRequest;
use crate::model::sidebar::api as sidebar_api;
use crate::model::sidebar::worker as sidebar_worker;
use crate::model::types::Bot;

pub const DIALOG_KEY: &str = "fork-bot-dialog";
pub const MAX_BOT_NAME_CHARS: usize = 48;
pub const MAX_DESCRIPTION_CHARS: usize = 160;
const FORK_SUFFIX: &str = " (fork)";
pub const DEFAULT_AUTO_COMPACT_TOKENS: u64 = 300_000;
pub const PERSONAL_AUTO_COMPACT_TOKENS: u64 = 200_000;

const COMPACT_STOPS: &[u64] = &[100_000, 150_000, 200_000, 300_000, 500_000, 750_000];
const BOT_COLORS: &[(&str, &str)] = &[
    ("purple", "Purple"),
    ("blue", "Blue"),
    ("emerald", "Emerald"),
    ("amber", "Amber"),
    ("rose", "Rose"),
    ("slate", "Slate"),
];

/// Builds `<name> (fork)` clamped to [`MAX_BOT_NAME_CHARS`] while preserving ` (fork)`.
pub fn format_fork_bot_name(source_name: &str) -> String {
    let trimmed = source_name.trim();
    let max_base = MAX_BOT_NAME_CHARS - FORK_SUFFIX.len();
    let base: String = trimmed.chars().take(max_base).collect();
    format!("{}{FORK_SUFFIX}", base.trim_end())
}

fn clamp_chars(edit: &mut TextEdit, max: usize) {
    if edit.text.chars().count() > max {
        let clamped: String = edit.text.chars().take(max).collect();
        *edit = TextEdit::new(clamped);
    }
}

fn swatch_color(name: &str, dark: bool) -> Color {
    match name {
        "blue" => rune::oklch(if dark { 0.60 } else { 0.55 }, 0.16, 255.0),
        "emerald" => rune::oklch(if dark { 0.62 } else { 0.55 }, 0.15, 160.0),
        "amber" => rune::oklch(if dark { 0.72 } else { 0.64 }, 0.16, 70.0),
        "rose" => rune::oklch(if dark { 0.64 } else { 0.56 }, 0.17, 15.0),
        "slate" => rune::oklch(if dark { 0.50 } else { 0.52 }, 0.02, 255.0),
        _ => rune::oklch(if dark { 0.60 } else { 0.55 }, 0.16, 295.0),
    }
}

fn format_tokens(tokens: u64) -> String {
    format!("{}k", tokens / 1_000)
}

#[derive(Clone, Debug)]
pub struct ForkDialog {
    pub bot_id: String,
    pub project_label: Option<String>,
    pub personal: bool,
    pub name: TextEdit,
    pub belongs_to: TextEdit,
    pub description: TextEdit,
    pub icon: String,
    pub color: String,
    pub instructions: TextEdit,
    pub model: String,
    pub auto_compact_tokens: u64,
    pub auto_compact_on_idle: bool,
    pub keep_context: bool,
    pub quota_resume_enabled: bool,
    pub utility: String,
    pub folder: TextEdit,
    pub source_compactor_model: Option<String>,
    pub source_utility: Option<String>,
    pub pending: bool,
    pub error: Option<String>,
}

impl ForkDialog {
    pub fn from_bot(bot: &Bot, project_label: Option<String>) -> Self {
        let personal = bot.personal();
        let default_threshold = if personal {
            PERSONAL_AUTO_COMPACT_TOKENS
        } else {
            DEFAULT_AUTO_COMPACT_TOKENS
        };
        let utility = bot
            .details
            .utility
            .clone()
            .unwrap_or_else(|| "general".to_owned());
        Self {
            bot_id: bot.id.clone(),
            project_label,
            personal,
            name: TextEdit::new(format_fork_bot_name(&bot.name)),
            belongs_to: TextEdit::new(if personal {
                bot.belongs_to.clone()
            } else {
                String::new()
            }),
            description: TextEdit::new(bot.description.clone()),
            icon: if bot.icon.is_empty() {
                "avatar:200".to_owned()
            } else {
                bot.icon.clone()
            },
            color: if bot.color.is_empty() {
                "purple".to_owned()
            } else {
                bot.color.clone()
            },
            instructions: TextEdit::new(bot.details.instructions.clone()),
            model: bot.selected_model.clone().unwrap_or_default(),
            auto_compact_tokens: bot.details.auto_compact_tokens.unwrap_or(default_threshold),
            auto_compact_on_idle: bot.details.auto_compact_on_idle,
            keep_context: bot.details.context_enabled,
            quota_resume_enabled: bot.details.quota_resume_enabled.unwrap_or(true),
            utility: utility.clone(),
            folder: TextEdit::default(),
            source_compactor_model: bot.details.compactor_model.clone(),
            source_utility: bot.details.utility.clone(),
            pending: false,
            error: None,
        }
    }

    pub fn can_submit(&self) -> bool {
        !self.name.text.trim().is_empty() && !self.pending
    }

    pub fn to_request(&self) -> ForkBotRequest {
        let trim_opt = |s: &str| {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        };
        let utility_changed = self.source_utility.as_deref() != Some(self.utility.as_str());
        ForkBotRequest {
            name: self.name.text.trim().to_owned(),
            description: trim_opt(&self.description.text),
            icon: Some(self.icon.clone()),
            color: Some(self.color.clone()),
            instructions: trim_opt(&self.instructions.text),
            model: trim_opt(&self.model),
            compactor_model: if utility_changed && self.source_compactor_model.is_some() {
                Some(String::new())
            } else {
                None
            },
            auto_compact_tokens: Some(self.auto_compact_tokens),
            auto_compact_on_idle: Some(self.auto_compact_on_idle),
            context_enabled: Some(self.keep_context),
            quota_resume_enabled: Some(self.quota_resume_enabled),
            utility: utility_changed.then(|| self.utility.clone()),
            belongs_to: self
                .personal
                .then(|| trim_opt(&self.belongs_to.text))
                .flatten(),
            folder: self.personal.then(|| trim_opt(&self.folder.text)).flatten(),
        }
    }
}

impl State {
    pub fn open_fork_dialog_impl(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let project_label = self
            .sidebar
            .store
            .projects
            .iter()
            .find(|p| p.id == bot.details.project_id)
            .map(|p| p.name.clone());
        self.sidebar.fork = Some(ForkDialog::from_bot(bot, project_label));
    }

    pub fn close_fork_dialog(&mut self) {
        if self.sidebar.fork.as_ref().is_some_and(|f| f.pending) {
            return;
        }
        self.sidebar.fork = None;
    }

    pub fn submit_fork_dialog(&mut self) {
        let Some(form) = self.sidebar.fork.as_mut() else {
            return;
        };
        if !form.can_submit() {
            return;
        }
        form.pending = true;
        form.error = None;
        let bot_id = form.bot_id.clone();
        let request = form.to_request();
        self.ask(super::super::Request::ForkBot { bot_id, request });
    }

    pub(in crate::ui) fn bot_forked(&mut self, bot_id: &str, result: Result<Bot, String>) {
        match result {
            Ok(created) => {
                self.sidebar.fork = None;
                let new_id = created.id.clone();
                self.bots.retain(|b| b.id != new_id);
                self.bots.push(created);
                self.sort_bots();
                self.select(&new_id);
                self.ask(super::super::Request::Bots);
                self.sidebar
                    .ask(sidebar_worker::Command::Fetch(sidebar_api::Want::Projects));
                self.sidebar
                    .ask(sidebar_worker::Command::Fetch(sidebar_api::Want::Sessions));
            }
            Err(err) => {
                if let Some(form) = self.sidebar.fork.as_mut()
                    && form.bot_id == bot_id
                {
                    form.pending = false;
                    form.error = Some(if err.is_empty() {
                        "Could not fork bot".to_owned()
                    } else {
                        err
                    });
                }
            }
        }
    }
}

fn field_label(theme: &Theme, title: &str, hint: Option<&str>) -> El {
    let mut line = row().gap(space::XS).center_y().child(
        text(title.to_owned())
            .font(theme.text(size::TINY, 550.0))
            .color(theme.muted),
    );
    if let Some(hint) = hint {
        line = line.child(
            text(hint.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );
    }
    line
}

fn styled_input(
    theme: &Theme,
    key: &str,
    value: &TextEdit,
    placeholder: &str,
    disabled: bool,
    on_edit: fn(&mut State) -> &mut TextEdit,
) -> El {
    let mut input = text_input(value, theme.text(size::UI, 400.0))
        .key(key.to_owned())
        .w_full()
        .px(space::S)
        .py(6.0)
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .color(theme.fg)
        .caret_color(theme.accent)
        .placeholder(placeholder.to_owned(), theme.faint)
        .on_edit(on_edit);
    if disabled {
        input = input.disabled(true).opacity(0.6);
    }
    input
}

fn toggle_row(
    theme: &Theme,
    key: &str,
    title: &str,
    help: &str,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(&mut State) + 'static,
) -> El {
    let mut check = row()
        .size(15.0, 15.0)
        .shrink_by(0.0)
        .mt(2.0)
        .radius(4.0)
        .center()
        .border(1.2, if checked { theme.accent } else { theme.border });
    if checked {
        check = check
            .fill(theme.accent)
            .child(icons::view(&icons::TICK, 10.0, Color::WHITE));
    }
    let mut r = kit::focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .px(space::M)
        .py(space::S)
        .gap(space::S)
        .role("checkbox")
        .label(title.to_owned())
        .hover_fill(theme.hover)
        .child(check)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(title.to_owned())
                        .font(theme.text(size::SMALL, 550.0))
                        .color(theme.fg),
                )
                .child(
                    text(help.to_owned())
                        .font(theme.text(size::MICRO, 400.0))
                        .color(theme.faint)
                        .wrap()
                        .w_full(),
                ),
        );
    if disabled {
        r = r.disabled(true).opacity(0.55);
    } else {
        r = r.on_press(on_toggle);
    }
    r
}

pub fn dialog(s: &State, theme: &Theme) -> Option<El> {
    let form = s.sidebar.fork.as_ref()?;
    let title = if form.personal {
        "Fork personal bot"
    } else {
        "Fork bot"
    };
    let name_placeholder = if form.personal {
        "Sam\u{2019}s assistant"
    } else {
        "Release Manager"
    };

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
        },
        56.0,
        theme,
    );

    let name_input = styled_input(
        theme,
        "fork-name-input",
        &form.name,
        name_placeholder,
        form.pending,
        |st| &mut st.sidebar.fork.as_mut().expect("fork dialog open").name,
    )
    .on_input_change(|st: &mut State, _tx: &mut Tx| {
        if let Some(f) = &mut st.sidebar.fork {
            clamp_chars(&mut f.name, MAX_BOT_NAME_CHARS);
        }
    })
    .autofocus();

    let header_row = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(preview)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(field_label(theme, "Name", None))
                .child(name_input),
        );

    let mut body_col = col().w_full().px(space::L).pb(space::M).gap(space::M);
    body_col = body_col.child(header_row);

    if form.personal {
        body_col = body_col.child(
            col()
                .w_full()
                .gap(space::XS)
                .child(field_label(theme, "Belongs to", Some("(optional)")))
                .child(styled_input(
                    theme,
                    "fork-belongs-to-input",
                    &form.belongs_to,
                    "e.g. Sam",
                    form.pending,
                    |st| &mut st.sidebar.fork.as_mut().expect("fork").belongs_to,
                )),
        );
    }

    let toggles = col()
        .w_full()
        .radius(radius::M)
        .border(1.0, theme.border.alpha(0.75))
        .fill(theme.canvas.alpha(0.5))
        .child(toggle_row(
            theme,
            "fork-quota-resume",
            "Proactive quota-reset reminder",
            "When 5h quota reaches 90% while this bot is running or waiting on active sessions or subagents, automatically schedule a one-time follow-up after the reset.",
            form.quota_resume_enabled,
            form.pending,
            |st| {
                if let Some(f) = &mut st.sidebar.fork {
                    f.quota_resume_enabled = !f.quota_resume_enabled;
                }
            },
        ))
        .child(el().w_full().h(1.0).fill(theme.border.alpha(0.6)))
        .child(toggle_row(
            theme,
            "fork-auto-compact-idle",
            "Auto-compact after 1 hour of inactivity",
            "Compacts once after 1h idle so an expired cache isn't reloaded in full; won't re-compact until a new message arrives.",
            form.auto_compact_on_idle,
            form.pending,
            |st| {
                if let Some(f) = &mut st.sidebar.fork {
                    f.auto_compact_on_idle = !f.auto_compact_on_idle;
                }
            },
        ))
        .child(el().w_full().h(1.0).fill(theme.border.alpha(0.6)))
        .child(toggle_row(
            theme,
            "fork-keep-context",
            "Keep Bot Context",
            "Maintain a concise page of lasting facts outside the chat history.",
            form.keep_context,
            form.pending,
            |st| {
                if let Some(f) = &mut st.sidebar.fork {
                    f.keep_context = !f.keep_context;
                }
            },
        ));
    body_col = body_col.child(toggles);

    let desc_input = styled_input(
        theme,
        "fork-description-input",
        &form.description,
        "What is this bot for?",
        form.pending,
        |st| &mut st.sidebar.fork.as_mut().expect("fork").description,
    )
    .on_input_change(|st: &mut State, _tx: &mut Tx| {
        if let Some(f) = &mut st.sidebar.fork {
            clamp_chars(&mut f.description, MAX_DESCRIPTION_CHARS);
        }
    });
    body_col = body_col.child(
        col()
            .w_full()
            .gap(space::XS)
            .child(field_label(theme, "Description", Some("(optional)")))
            .child(desc_input),
    );

    // Avatar strip (first 12 robots, plus 3D characters for personal bots).
    let mut avatars = row().w_full().flex_wrap().gap(space::XS);
    if form.personal {
        for (slug, _) in avatar::CHARACTERS {
            let icon_val = format!("3d:{slug}");
            let active = form.icon == icon_val;
            let pick = icon_val.clone();
            avatars = avatars.child(
                kit::focusable(row(), theme)
                    .key(format!("fork-avatar-3d-{slug}"))
                    .size(34.0, 34.0)
                    .center()
                    .radius(radius::M)
                    .border(
                        if active { 2.0 } else { 1.0 },
                        if active { theme.accent } else { theme.border },
                    )
                    .on_press(move |st: &mut State| {
                        if let Some(f) = &mut st.sidebar.fork {
                            f.icon = pick.clone();
                        }
                    })
                    .child(avatar::view(
                        avatar::Face {
                            name: slug,
                            icon: &icon_val,
                            color: &form.color,
                            mood: avatar::Mood::Idle,
                        },
                        28.0,
                        theme,
                    )),
            );
        }
    }
    for (idx, (slug, _)) in avatar::ROBOTS.iter().take(12).enumerate() {
        let icon_val = format!("avatar:{}", 200 + idx);
        let active = form.icon == icon_val;
        let pick = icon_val.clone();
        avatars = avatars.child(
            kit::focusable(row(), theme)
                .key(format!("fork-avatar-{idx}"))
                .size(34.0, 34.0)
                .center()
                .radius(radius::M)
                .border(
                    if active { 2.0 } else { 1.0 },
                    if active { theme.accent } else { theme.border },
                )
                .on_press(move |st: &mut State| {
                    if let Some(f) = &mut st.sidebar.fork {
                        f.icon = pick.clone();
                    }
                })
                .child(avatar::view(
                    avatar::Face {
                        name: slug,
                        icon: &icon_val,
                        color: &form.color,
                        mood: avatar::Mood::Idle,
                    },
                    28.0,
                    theme,
                )),
        );
    }
    body_col = body_col.child(
        col()
            .w_full()
            .gap(space::XS)
            .child(field_label(theme, "Avatar", None))
            .child(avatars),
    );

    let mut swatches = row().w_full().flex_wrap().gap(space::XS);
    for (slug, label) in BOT_COLORS {
        let active = form.color == *slug;
        let pick = (*slug).to_owned();
        swatches = swatches.child(
            kit::focusable(row(), theme)
                .key(format!("fork-color-{slug}"))
                .size(28.0, 28.0)
                .center()
                .radius(radius::M)
                .border(
                    if active { 2.0 } else { 1.0 },
                    if active { theme.accent } else { theme.border },
                )
                .role("radio")
                .label((*label).to_owned())
                .cursor(Cursor::Pointer)
                .on_press(move |st: &mut State| {
                    if let Some(f) = &mut st.sidebar.fork {
                        f.color = pick.clone();
                    }
                })
                .child(
                    el().size(14.0, 14.0)
                        .radius(7.0)
                        .fill(swatch_color(slug, theme.dark)),
                ),
        );
    }
    body_col = body_col.child(
        col()
            .w_full()
            .gap(space::XS)
            .child(field_label(theme, "Color", None))
            .child(swatches),
    );

    let instructions_input = styled_input(
        theme,
        "fork-instructions-input",
        &form.instructions,
        if form.personal {
            "Help with homework, keep the shopping list, remind me about appointments."
        } else {
            "Track release readiness across workspaces, summarize PRs, and escalate blockers."
        },
        form.pending,
        |st| &mut st.sidebar.fork.as_mut().expect("fork").instructions,
    );
    body_col = body_col.child(
        col()
            .w_full()
            .gap(space::XS)
            .child(field_label(theme, "Instructions", None))
            .child(instructions_input)
            .child(
                text("How the bot behaves. Included in its context.")
                    .font(theme.text(size::MICRO, 400.0))
                    .color(theme.faint),
            ),
    );

    let model_text = if form.model.trim().is_empty() {
        "Default model".to_owned()
    } else {
        form.model.clone()
    };
    let mut model_row = row()
        .w_full()
        .px(space::S)
        .py(6.0)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .child(
            text(model_text)
                .font(theme.text(size::UI, 400.0))
                .color(if form.model.trim().is_empty() {
                    theme.faint
                } else {
                    theme.fg
                })
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if !form.model.trim().is_empty() && !form.pending {
        model_row = model_row.child(kit::small_button(
            theme,
            "fork-model-clear",
            None,
            "Clear",
            Look::Quiet,
            |st: &mut State| {
                if let Some(f) = &mut st.sidebar.fork {
                    f.model.clear();
                }
            },
        ));
    }

    let stop_idx = COMPACT_STOPS
        .iter()
        .position(|v| *v >= form.auto_compact_tokens)
        .unwrap_or(COMPACT_STOPS.len() - 1);
    let compact_col = col()
        .w_full()
        .gap(space::XS)
        .child(field_label(
            theme,
            "Auto-compact threshold",
            Some(&format!("({})", format_tokens(form.auto_compact_tokens))),
        ))
        .child(kit::step_slider(
            theme,
            "fork-compact-slider",
            220.0,
            COMPACT_STOPS.len(),
            Some(stop_idx),
            "Auto-compact threshold",
            |st: &mut State, idx, _tx| {
                if let (Some(f), Some(val)) = (&mut st.sidebar.fork, COMPACT_STOPS.get(idx)) {
                    f.auto_compact_tokens = *val;
                }
            },
        ));

    body_col = body_col.child(
        row()
            .w_full()
            .gap(space::L)
            .flex_wrap()
            .child(
                col()
                    .grow(1.0)
                    .min_w(180.0)
                    .gap(space::XS)
                    .child(field_label(theme, "Model", None))
                    .child(model_row)
                    .child(
                        text("Leave unset to use the default model.")
                            .font(theme.text(size::MICRO, 400.0))
                            .color(theme.faint),
                    ),
            )
            .child(col().grow(1.0).min_w(220.0).child(compact_col)),
    );

    let mut utility_row = row().gap(space::XS);
    for (sec, label) in [("general", "General"), ("private", "Private")] {
        let active = form.utility == sec;
        let pick = sec.to_owned();
        utility_row = utility_row.child(kit::small_button(
            theme,
            &format!("fork-utility-{sec}"),
            None,
            label,
            if active { Look::Accent } else { Look::Quiet },
            move |st: &mut State| {
                if let Some(f) = &mut st.sidebar.fork {
                    f.utility = pick.clone();
                }
            },
        ));
    }
    body_col = body_col.child(
        col()
            .w_full()
            .gap(space::XS)
            .child(field_label(theme, "Utility model", None))
            .child(utility_row)
            .child(
                text("Does this bot's background work: shortening, notes, handoffs.")
                    .font(theme.text(size::MICRO, 400.0))
                    .color(theme.faint),
            ),
    );

    if form.personal {
        body_col = body_col.child(
            col()
                .w_full()
                .gap(space::XS)
                .child(field_label(
                    theme,
                    "Folder",
                    Some("(optional — leave blank for a new folder)"),
                ))
                .child(styled_input(
                    theme,
                    "fork-folder-input",
                    &form.folder,
                    "/home/user/Documents/family",
                    form.pending,
                    |st| &mut st.sidebar.fork.as_mut().expect("fork").folder,
                )),
        );
    }

    if let Some(err) = &form.error {
        body_col = body_col.child(
            row()
                .key("fork-error")
                .w_full()
                .px(space::M)
                .py(space::S)
                .radius(radius::M)
                .fill(theme.danger.alpha(0.12))
                .border(1.0, theme.danger.alpha(0.4))
                .role("alert")
                .child(
                    text(err.clone())
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.danger)
                        .wrap()
                        .w_full(),
                ),
        );
    }

    let scroll_body = theme.kit.scroll_bar(
        col()
            .w_full()
            .min_h(0.0)
            .max_h(520.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.5))
            .pt(space::S)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(body_col),
    );

    let mut cancel_btn = kit::small_button(
        theme,
        "fork-cancel",
        None,
        "Cancel",
        Look::Quiet,
        |st: &mut State| st.close_fork_dialog(),
    );
    if form.pending {
        cancel_btn = cancel_btn.disabled(true).opacity(0.5);
    }
    let mut submit_btn = kit::small_button(
        theme,
        "fork-submit",
        Some(&icons::GIT_FORK),
        if form.pending {
            "Forking…"
        } else {
            "Fork bot"
        },
        Look::Accent,
        |st: &mut State| st.submit_fork_dialog(),
    );
    if !form.can_submit() {
        submit_btn = submit_btn.disabled(true).opacity(0.5);
    }
    let footer = row()
        .w_full()
        .px(space::L)
        .pb(space::L)
        .pt(space::S)
        .gap(space::S)
        .justify_end()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.6))
        .child(cancel_btn)
        .child(submit_btn);

    Some(kit::dialog(
        theme,
        Dialog {
            key: DIALOG_KEY,
            title,
            subtitle: form.project_label.clone(),
            width: 600.0,
            body: scroll_body,
            footer: Some(footer),
        },
        |st: &mut State| st.close_fork_dialog(),
    ))
}
