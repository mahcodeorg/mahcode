//! The facts about the bot: its context and settings, what a personal bot may do, its Bot
//! Context, schedules and agent mailbox.

use chrono::Utc;
use rune::{El, col, row};

use super::super::State;
use super::super::kit::{self, Head, Look, Theme, Tone, icons, size, space};
use crate::model::overview::api::Want;
use crate::model::overview::store::Section;
use crate::model::overview::text::{self, plural};
use crate::model::sidebar::model_info::{GaugeLevel, gauge_level};
use crate::model::types::Bot;

/// Fill colour for the context meter bar based on `ratio = used / auto_compact_tokens`.
pub fn context_bar_color(theme: &Theme, ratio: f32) -> rune::Color {
    match gauge_level(ratio) {
        GaugeLevel::Ok => theme.accent,
        GaugeLevel::Warn => theme.warn,
        GaugeLevel::Danger => theme.danger,
    }
}

/// The permission switches the daemon knows.
const PERMISSIONS: usize = 9;

/// What a section shows: its data, else why there is none, else that it is on its way. A read
/// that failed after one that worked says so above the older data.
pub(super) fn loaded<T: ?Sized>(
    theme: &Theme,
    key: &str,
    section: &Section<'_, T>,
    retry: Want,
    reduced_motion: bool,
    body: impl FnOnce(&T) -> El,
) -> El {
    let failed = section.error.map(|error| {
        kit::error(
            theme,
            &format!("{key}-error"),
            error,
            Some(move |s: &mut State| s.request(retry.clone())),
        )
    });
    match section.data {
        Some(data) => col()
            .w_full()
            .gap(space::XS)
            .children(failed)
            .child(body(data).key(format!("{key}-content"))),
        None => failed.unwrap_or_else(|| {
            kit::skeleton(theme, 3, section.loading && !reduced_motion)
                .key(format!("{key}-loading"))
        }),
    }
}

/// A folding card bound to the app's fold state.
pub(super) fn section(
    s: &State,
    theme: &Theme,
    id: &'static str,
    head: Head<'_>,
    action: Option<El>,
    body: El,
) -> El {
    kit::section_compact(
        theme,
        &format!("section-{id}"),
        head,
        action,
        s.overview.is_open(id),
        move |s: &mut State| s.overview.fold(id),
        body,
    )
}

/// Folders a personal bot waits to be given. Answering comes in the chat of the web app.
pub fn access(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    let pending: Vec<_> = s
        .chats
        .get(&bot.session_id)?
        .access
        .iter()
        .filter(|r| r.status == "pending")
        .collect();
    if pending.is_empty() {
        return None;
    }
    let mut block = kit::card(theme)
        .key("overview-access")
        .padding(space::M)
        .gap(space::XS);
    for request in pending {
        let how = if request.write {
            "Asks to read and change"
        } else {
            "Asks to read"
        };
        block = block
            .child(kit::info_row(
                theme,
                &icons::FOLDER,
                how,
                "",
                theme.shades(Tone::Warn).ink,
            ))
            .child(kit::note(theme, &request.path, theme.fg));
        if !request.reason.is_empty() {
            block = block.child(kit::note(theme, &request.reason, theme.muted));
        }
    }
    Some(block)
}

/// Context use and the settings around compaction, as two parts of one card.
pub fn context(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> [El; 2] {
    let details = &bot.details;
    let used = details.context_tokens.unwrap_or(0);
    let threshold = details.auto_compact_tokens.unwrap_or(0);
    let ratio = (threshold > 0).then(|| (used as f32 / threshold as f32).min(1.0));
    let figure = if threshold > 0 {
        format!(
            "{} / {}",
            text::token_count(used),
            text::token_count(threshold)
        )
    } else {
        format!("{} (auto off)", text::token_count(used))
    };
    let store = &s.overview.store;
    let models = store.models().data.unwrap_or_default();
    let compactor = match &details.compactor_model {
        Some(id) => text::model_name(id, models),
        None => text::utility_line(
            details.utility.as_deref().unwrap_or("general"),
            store.utility().data,
            models,
        ),
    };
    let mut auto = if threshold > 0 {
        format!("Auto {}", text::token_count(threshold))
    } else {
        "Auto off".to_owned()
    };
    if details.auto_compact_on_idle {
        auto.push_str(" · 1h idle");
    }
    if details.context_enabled {
        auto.push_str(" · Context");
    }
    auto.push_str(&format!(" · Keep {} turns", details.keep_recent_turns));
    let busy = s.overview.compacting.contains(&bot.id)
        || bot.compacting
        || bot.summarizing
        || bot.handing_off;
    let can_inspect = bot.compacting && !bot.summarizing;
    let session_id = bot.session_id.clone();
    let mut compact = if can_inspect {
        kit::focusable(rune::row(), theme)
            .key("compact-now")
            .h(26.0)
            .px(space::S)
            .gap(space::XS + 2.0)
            .center_y()
            .radius(kit::radius::S)
            .border(1.0, theme.hairline)
            .hover_fill(theme.fg.alpha(0.05))
            .role("button")
            .label("Inspect live compaction")
            .on_press(move |s: &mut State| {
                s.open_compaction_live_from(&session_id, Some("compact-now"))
            })
            .child(kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion))
            .child(
                rune::text("Compacting…")
                    .font(theme.text(kit::size::TINY, 500.0))
                    .color(theme.fg),
            )
    } else if bot.summarizing || bot.handing_off {
        rune::row()
            .key("compact-now")
            .h(26.0)
            .px(space::S)
            .gap(space::XS + 2.0)
            .center_y()
            .radius(kit::radius::S)
            .border(1.0, theme.hairline)
            .child(kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion))
            .child(
                rune::text(if bot.handing_off {
                    "Handing off…"
                } else {
                    "Summarizing…"
                })
                .font(theme.text(kit::size::TINY, 500.0))
                .color(theme.muted),
            )
    } else {
        kit::small_button(
            theme,
            "compact-now",
            Some(&icons::COMPACT),
            if busy { "Compacting…" } else { "Compact now" },
            Look::Quiet,
            State::compact_bot,
        )
    };
    if !can_inspect && (busy || bot.running()) {
        compact = compact.disabled(true).opacity(0.45);
    }
    let mut meter = col()
        .key("section-context")
        .w_full()
        .px(4.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    rune::text(format!("Context: {figure}"))
                        .font(theme.text(size::TINY, 500.0))
                        .color(theme.muted)
                        .grow(1.0)
                        .truncate(),
                )
                .child(compact),
        );
    if let Some(ratio) = ratio {
        let fill = context_bar_color(theme, ratio);
        meter = meter.child(
            row()
                .w_full()
                .h(6.0)
                .shrink_by(0.0)
                .radius(kit::radius::PILL)
                .fill(theme.fg.alpha(0.10))
                .child(
                    rune::el()
                        .key("context-fill")
                        .h(6.0)
                        .w_frac(ratio.clamp(0.0, 1.0))
                        .radius(kit::radius::PILL)
                        .fill(fill),
                ),
        );
    }
    if let Some((about, words, false)) = &s.overview.said
        && about == &bot.id
    {
        meter = meter.child(kit::note(theme, words, theme.muted));
    }
    let settings_bot_id = bot.id.clone();
    let settings = row()
        .key("context-settings")
        .w_full()
        .px(4.0)
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::HAIR)
                .child(
                    rune::text(compactor)
                        .font(theme.text(10.0, 500.0))
                        .color(theme.muted)
                        .truncate(),
                )
                .child(
                    rune::text(auto)
                        .font(theme.text(10.0, 400.0))
                        .color(theme.faint)
                        .truncate(),
                ),
        )
        .child(kit::small_button(
            theme,
            "overview-settings",
            Some(&icons::SETTINGS),
            "Bot settings",
            Look::Quiet,
            move |s: &mut State| {
                s.open_preferences(
                    &settings_bot_id,
                    crate::model::settings::SettingsPage::General,
                );
            },
        ));
    [meter, settings]
}

/// What a personal bot belongs to, may reach, and who it talks to.
pub fn personal(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    if !bot.personal() {
        return None;
    }
    let details = &bot.details;
    let on = |key: &str| details.permissions.get(key) == Some(&true);
    let locked = !(on("files") && on("files_elsewhere"));
    let allowed = details.permissions.values().filter(|v| **v).count();
    let mut body = col().w_full().gap(space::XS);
    if !bot.belongs_to.is_empty() {
        body = body.child(kit::info_row(
            theme,
            &icons::USER,
            &format!("Belongs to {}", bot.belongs_to),
            "",
            theme.muted,
        ));
    }
    if let Some(folder) = details.folder.as_deref().filter(|f| !f.is_empty()) {
        body = body.child(
            row()
                .w_full()
                .gap(space::S)
                .child(icons::view(&icons::FOLDER, 13.0, theme.muted))
                .child(kit::note(theme, folder, theme.muted).grow(1.0).min_w(0.0)),
        );
    }
    let warn = theme.shades(Tone::Warn).ink;
    body = body
        .child(if locked {
            kit::info_row(theme, &icons::LOCK, "Locked to its folder", "", theme.muted)
        } else {
            kit::info_row(
                theme,
                &icons::UNLOCK,
                "Unlocked: reaches your files",
                "",
                warn,
            )
        })
        .child(kit::info_row(
            theme,
            &icons::SHIELD,
            "Permissions",
            &format!("{allowed} of {PERMISSIONS} on"),
            theme.muted,
        ));
    let telegram = s.overview.store.telegram();
    if let Some(data) = telegram.data
        && let Some(entry) = data.bots.iter().find(|b| b.bot_id == bot.id)
    {
        let ready = data.state != "not_connected" && data.enabled;
        let summary = match (&entry.paired, entry.invite) {
            (Some(paired), _) => paired.name.clone(),
            (None, true) => "Invite sent".to_owned(),
            (None, false) if ready => String::new(),
            _ => "Not set up".to_owned(),
        };
        body = body.child(kit::info_row(
            theme,
            &icons::PLANE,
            "Telegram",
            &summary,
            theme.muted,
        ));
    } else if let Some(error) = telegram.error {
        body = body.child(kit::error(
            theme,
            "telegram-error",
            error,
            Some(|s: &mut State| s.request(Want::Telegram)),
        ));
    }
    let blocked = s.overview.store.blocked(&bot.id);
    if let Some(error) = blocked.error {
        body = body.child(kit::note(theme, error, theme.danger));
    }
    if let Some(items) = blocked.data
        && !items.is_empty()
    {
        body = body.child(kit::note(theme, "Refused by the lock", warn));
        for item in items.iter().take(5) {
            let at = text::parse_time(&item.at).map_or_else(String::new, text::date_time);
            let line = format!("{at}  {}  {}", item.tool, item.detail);
            body = body.child(kit::note(theme, line.trim(), theme.muted));
        }
        if items.iter().all(|i| i.detail.is_empty()) {
            body = body.child(kit::note(
                theme,
                "Details are hidden while the chat is private.",
                theme.faint,
            ));
        }
    }
    Some(section(
        s,
        theme,
        "personal",
        Head {
            icon: &icons::SHIELD,
            title: "Personal bot",
            count: None,
            extra: None,
            note: (!locked).then(|| ("Unlocked".to_owned(), warn)),
            summary: None,
        },
        None,
        body,
    ))
}

pub fn bot_context(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    if !bot.details.context_enabled || bot.private {
        return None;
    }
    let data = s.overview.store.context(&bot.id);
    let updating = data.data.is_some_and(|c| c.updating);
    let failure = if updating {
        data.error
    } else {
        data.data
            .and_then(|c| c.last_error.as_deref())
            .or(data.error)
    };
    let mut header = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(icons::view(&icons::BOOK, 14.0, theme.muted))
        .child(
            rune::text("BOT CONTEXT")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .shrink_by(0.0),
        );
    if updating {
        header = header.child(
            rune::text("Updating…")
                .font(theme.text(size::TINY, 500.0))
                .color(theme.accent)
                .shrink_by(0.0),
        );
    }
    header = header.child(rune::el().grow(1.0)).child(icons::view(
        &icons::CHEVRON_RIGHT,
        13.0,
        theme.faint,
    ));
    let summary = if let Some(context) = data.data {
        let active = context
            .items
            .iter()
            .filter(|i| i.status == "active")
            .count() as u64;
        let updated = context.updated_at.and_then(text::from_ms).map_or_else(
            || "never updated".to_owned(),
            |at| format!("updated {}", text::ago(at, Utc::now())),
        );
        (
            format!("{} · {updated}", plural(active, "active item")),
            theme.muted,
        )
    } else if data.error.is_some() {
        ("Unavailable".to_owned(), theme.muted)
    } else {
        ("Loading…".to_owned(), theme.faint)
    };
    let summary = if data.data.is_none() && data.error.is_none() && data.loading {
        kit::loading_line(
            theme,
            "bot-context-summary-loading",
            &summary.0,
            !theme.avatar_motion,
        )
    } else {
        rune::text(summary.0)
            .font(theme.text(size::SMALL, 400.0))
            .color(summary.1)
            .truncate()
            .w_full()
    };
    let mut inner = col().w_full().gap(2.0).child(header).child(summary);
    if let Some(context) = data.data {
        if context.building {
            let mut words =
                "Reading history for the first time. The bot gets the page when done.".to_owned();
            if let (Some(read), Some(total @ 1..)) = (context.read_messages, context.total_messages)
            {
                words.push_str(&format!(
                    " Read {read} of {} ({}%).",
                    plural(total, "message"),
                    read * 100 / total
                ));
            }
            inner = inner.child(kit::note(theme, &words, theme.accent));
        }
        if !context.updating && context.pending_messages > 0 {
            inner = inner.child(
                rune::text(format!(
                    "{} not processed yet",
                    plural(context.pending_messages, "new message")
                ))
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .truncate()
                .w_full(),
            );
        }
    }
    if let Some(err) = failure {
        inner = inner.child(
            rune::text(err.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(theme.danger)
                .wrap()
                .max_lines(2)
                .w_full(),
        );
    }
    let open_bot_id = bot.id.clone();
    Some(
        kit::focusable(col(), theme)
            .key("open-bot-context")
            .w_full()
            .px(4.0)
            .py(4.0)
            .radius(kit::radius::S)
            .hover_fill(theme.fg.alpha(0.05))
            .role("button")
            .label("Open Bot Context")
            .on_press(move |s: &mut State| s.open_bot_context(&open_bot_id))
            .child(inner),
    )
}

pub fn schedules(s: &State, bot: &Bot, theme: &Theme) -> El {
    let data = s.overview.store.schedules(&bot.id);
    let (pill_label, pill_tone) = match data.data {
        Some(list) => (
            list.len().to_string(),
            if list.is_empty() {
                Tone::Neutral
            } else {
                Tone::Success
            },
        ),
        None if data.error.is_some() => ("!".to_owned(), Tone::Danger),
        None => ("…".to_owned(), Tone::Neutral),
    };
    let chevron_color = if s.overview.schedules_hovered {
        theme.faint
    } else {
        rune::Color::TRANSPARENT
    };
    let open_id = bot.id.clone();
    let main_btn = kit::focusable(row(), theme)
        .key("overview-schedules")
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .px(4.0)
        .gap(space::S)
        .center_y()
        .radius(kit::radius::S)
        .hover_fill(theme.fg.alpha(0.05))
        .on_hover_change(|s: &mut State, hovered, _| {
            s.overview.schedules_hovered = hovered;
        })
        .role("button")
        .label("Schedules")
        .help("Manage schedules in Bot settings")
        .on_press(move |s: &mut State| {
            s.open_preferences(&open_id, crate::model::settings::SettingsPage::Schedules);
        })
        .child(icons::view(&icons::CALENDAR, 14.0, theme.muted))
        .child(
            rune::text("SCHEDULES")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .shrink_by(0.0),
        )
        .child(kit::count_pill(theme, pill_tone, &pill_label))
        .child(rune::el().grow(1.0))
        .child(icons::view(&icons::CHEVRON_RIGHT, 13.0, chevron_color));
    let add_id = bot.id.clone();
    let add_btn = kit::focusable(row(), theme)
        .key("overview-schedules-add")
        .h(24.0)
        .px(6.0)
        .shrink_by(0.0)
        .gap(3.0)
        .center_y()
        .radius(kit::radius::S)
        .hover_fill(theme.fg.alpha(0.05))
        .role("button")
        .label("Add schedule")
        .on_press(move |s: &mut State| {
            s.open_preferences(&add_id, crate::model::settings::SettingsPage::Schedules);
            crate::ui::preferences::schedules::open_editor(s, None);
        })
        .child(icons::view(&icons::PLUS, 12.0, theme.accent))
        .child(
            rune::text("Add")
                .font(theme.text(size::TINY, 500.0))
                .color(theme.accent)
                .shrink_by(0.0),
        );
    let mut block = col().w_full().gap(2.0).child(
        row()
            .w_full()
            .gap(4.0)
            .center_y()
            .child(main_btn)
            .child(add_btn),
    );
    if let Some(error) = data.error {
        let retry = Want::Schedules(bot.id.clone());
        block = block.child(kit::error(
            theme,
            "schedules-error",
            error,
            Some(move |s: &mut State| s.request(retry.clone())),
        ));
    }
    block
}

/// Nothing while the mailbox is off.
pub fn mailbox(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    if bot.personal() {
        return None;
    }
    let data = s.overview.store.mailbox(&bot.id);
    let info = match data.data {
        Some(info) => info,
        None => {
            let error = data.error?;
            let retry = Want::Mailbox(bot.id.clone());
            return Some(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(
                        row()
                            .w_full()
                            .h(28.0)
                            .px(4.0)
                            .gap(space::S)
                            .center_y()
                            .child(icons::view(&icons::MAIL, 14.0, theme.muted))
                            .child(
                                rune::text("AGENT MAILBOX")
                                    .font(theme.text(size::TINY, 650.0))
                                    .color(theme.muted)
                                    .shrink_by(0.0),
                            ),
                    )
                    .child(kit::error(
                        theme,
                        "mailbox-error",
                        error,
                        Some(move |s: &mut State| s.request(retry.clone())),
                    )),
            );
        }
    };
    let mailbox = info.mailbox.as_ref().filter(|m| m.enabled)?;
    let now = Utc::now();
    let checking = mailbox.checking || s.overview.checking_mail.contains(&bot.id);
    let checked = mailbox
        .last_checked_at
        .and_then(text::from_ms)
        .map(|at| text::ago(at, now));
    let (icon, color, mut words) = if checking {
        (&icons::REFRESH, theme.muted, "Checking now…".to_owned())
    } else if let Some(error) = &mailbox.last_error {
        let when = checked
            .as_ref()
            .map_or_else(|| "Failing".to_owned(), |ago| format!("Failed {ago}"));
        (&icons::ALERT, theme.danger, format!("{when}: {error}"))
    } else if mailbox.waiting {
        let words = checked.as_ref().map_or_else(
            || "Waiting for bot".to_owned(),
            |ago| format!("Waiting for bot · checked {ago}"),
        );
        (&icons::CLOCK, theme.shades(Tone::Warn).ink, words)
    } else if let Some(ago) = &checked {
        (&icons::CHECK, theme.success, format!("Checked {ago}"))
    } else {
        (&icons::CLOCK, theme.faint, "Not checked yet".to_owned())
    };
    if let Some(change) = &mailbox.last_change
        && !checking
        && mailbox.last_error.is_none()
        && let Some(at) = text::from_ms(change.at)
    {
        words.push_str(&format!(
            " · Last from {}, {}",
            change.author,
            text::change_time(at, now)
        ));
    }
    let status_text = if let Some((about, said, false)) = &s.overview.said
        && about == &bot.id
        && !said.is_empty()
    {
        said.clone()
    } else {
        words.clone()
    };
    let help_text = if status_text != words {
        status_text.clone()
    } else {
        format!("{}\n{}", mailbox.file, words)
    };
    let open_id = bot.id.clone();
    let main_btn = kit::focusable(col(), theme)
        .key("overview-mailbox")
        .grow(1.0)
        .min_w(0.0)
        .px(4.0)
        .py(4.0)
        .gap(2.0)
        .radius(kit::radius::S)
        .hover_fill(theme.fg.alpha(0.05))
        .role("button")
        .label("Agent mailbox")
        .help(help_text)
        .on_press(move |s: &mut State| {
            s.open_preferences(&open_id, crate::model::settings::SettingsPage::Mailbox);
        })
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(icons::view(&icons::MAIL, 14.0, theme.muted))
                .child(
                    rune::text("AGENT MAILBOX")
                        .font(theme.text(size::TINY, 650.0))
                        .color(theme.muted)
                        .shrink_by(0.0),
                )
                .child(
                    rune::text(mailbox.file.clone())
                        .font(theme.mono(10.5))
                        .color(theme.faint)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    row()
                        .w(14.0)
                        .shrink_by(0.0)
                        .center()
                        .child(icons::view(icon, 12.0, color)),
                )
                .child(
                    rune::text(status_text)
                        .font(theme.text(size::TINY, 450.0))
                        .color(color)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    let mut check = kit::focusable(row(), theme)
        .key("mailbox-check")
        .size(24.0, 24.0)
        .shrink_by(0.0)
        .center()
        .radius(kit::radius::S)
        .hover_fill(theme.fg.alpha(0.07))
        .role("button")
        .label("Check mailbox now")
        .help("Check now")
        .on_press(State::check_mailbox)
        .child(if checking {
            kit::spinner_ring(theme, 13.0, theme.muted, false)
        } else {
            icons::view(&icons::REFRESH, 13.0, theme.faint)
        });
    if checking {
        check = check.disabled(true);
    }
    Some(
        row()
            .w_full()
            .gap(4.0)
            .items_start()
            .child(main_btn)
            .child(row().pt(2.0).shrink_by(0.0).child(check)),
    )
}
