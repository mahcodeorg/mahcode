//! The facts about the bot: its context and settings, what a personal bot may do, its Bot
//! Context, schedules and agent mailbox.

use chrono::Utc;
use rune::{El, col, row};

use super::super::State;
use super::super::kit::{self, Head, Look, Theme, Tone, icons, size, space};
use super::panel::head_button;
use crate::model::overview::api::Want;
use crate::model::overview::store::Section;
use crate::model::overview::text::{self, plural};
use crate::model::types::Bot;

/// The permission switches the daemon knows.
const PERMISSIONS: usize = 9;

/// What a section shows: its data, else why there is none, else that it is on its way. A read
/// that failed after one that worked says so above the older data.
pub(super) fn loaded<T: ?Sized>(
    theme: &Theme,
    key: &str,
    section: &Section<'_, T>,
    retry: Want,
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
        None => failed.unwrap_or_else(|| kit::skeleton(theme, 3).key(format!("{key}-loading"))),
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
    kit::section(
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
    let near = ratio.is_some_and(|r| r >= 0.85);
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
    let busy = s.overview.compacting.contains(&bot.id) || bot.compacting || bot.summarizing;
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
    } else if bot.summarizing {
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
                rune::text("Summarizing…")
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
    let fill = if near { theme.working } else { theme.accent };
    let mut meter = col().key("section-context").w_full().gap(6.0).child(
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
        let filled = kit::sweep(
            theme,
            kit::Sweep {
                seconds: 1.8,
                alpha: 0.35,
                is_bar: true,
                active: bot.running() && !reduced_motion,
                reduced_motion,
            },
            Some(rune::Color::srgb(0xFF_FF_FF)),
            rune::el()
                .w_full()
                .h(6.0)
                .radius(kit::radius::PILL)
                .fill(fill),
        );
        meter = meter.child(
            row()
                .w_full()
                .h(6.0)
                .shrink_by(0.0)
                .radius(kit::radius::PILL)
                .fill(theme.fg.alpha(0.10))
                .child(
                    rune::el()
                        .h(6.0)
                        .w_frac(ratio.clamp(0.0, 1.0))
                        .radius(kit::radius::PILL)
                        .clip_rounded(kit::radius::PILL)
                        .child(filled),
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
    let note = data
        .data
        .filter(|c| c.updating)
        .map(|_| ("Updating…".to_owned(), theme.accent));
    let body = loaded(
        theme,
        "bot-context",
        &data,
        Want::Context(bot.id.clone()),
        |context| {
            let active = context
                .items
                .iter()
                .filter(|i| i.status == "active")
                .count() as u64;
            let updated = context.updated_at.and_then(text::from_ms).map_or_else(
                || "never updated".to_owned(),
                |at| format!("updated {}", text::ago(at, Utc::now())),
            );
            let mut body = col().w_full().gap(space::XS).child(kit::note(
                theme,
                &format!("{} · {updated}", plural(active, "active item")),
                theme.chat_fg,
            ));
            if context.building {
                let mut words =
                    "Reading history for the first time. The bot gets the page when done."
                        .to_owned();
                if let (Some(read), Some(total @ 1..)) =
                    (context.read_messages, context.total_messages)
                {
                    words.push_str(&format!(
                        " Read {read} of {} ({}%).",
                        plural(total, "message"),
                        read * 100 / total
                    ));
                }
                body = body.child(kit::note(theme, &words, theme.accent));
            }
            if !context.updating && context.pending_messages > 0 {
                body = body.child(kit::note(
                    theme,
                    &format!(
                        "{} not processed yet",
                        plural(context.pending_messages, "new message")
                    ),
                    theme.faint,
                ));
            }
            if let Some(failure) = &context.last_error {
                body = body.child(kit::note(theme, failure, theme.danger).max_lines(2));
            }
            body
        },
    );
    let open_bot_id = bot.id.clone();
    let clickable_body = kit::focusable(col(), theme)
        .key("open-bot-context")
        .w_full()
        .gap(space::XS)
        .radius(kit::radius::S)
        .hover_fill(theme.fg.alpha(0.04))
        .role("button")
        .label("Open Bot Context")
        .on_press(move |s: &mut State| s.open_bot_context(&open_bot_id))
        .child(body);
    let open_btn_id = bot.id.clone();
    let open_action = head_button(theme, "bot-context-open", "Open", move |s: &mut State| {
        s.open_bot_context(&open_btn_id);
    });
    Some(section(
        s,
        theme,
        "botcontext",
        Head {
            icon: &icons::BOOK,
            title: "Bot Context",
            count: None,
            note,
            summary: None,
        },
        Some(open_action),
        clickable_body,
    ))
}

pub fn schedules(s: &State, bot: &Bot, theme: &Theme) -> El {
    let data = s.overview.store.schedules(&bot.id);
    let count = data.data.map(|list| {
        let tone = if list.is_empty() {
            Tone::Neutral
        } else {
            Tone::Success
        };
        (list.len().to_string(), tone)
    });
    let body = loaded(
        theme,
        "schedules",
        &data,
        Want::Schedules(bot.id.clone()),
        |list| {
            if list.is_empty() {
                return kit::note(theme, "No schedules yet.", theme.faint);
            }
            let now = Utc::now();
            let mut body = col().w_full().gap(space::S);
            for auto in list {
                let next = auto.next_run_at.as_deref().map_or_else(
                    || "unscheduled".to_owned(),
                    |at| text::parse_time(at).map_or_else(|| at.to_owned(), text::date_time),
                );
                let last = auto.last_run.as_ref().map(|run| {
                    let tone = match run.status.as_str() {
                        "succeeded" => Tone::Success,
                        "failed" => Tone::Danger,
                        "running" => Tone::Accent,
                        _ => Tone::Neutral,
                    };
                    let when = text::parse_time(&run.started_at)
                        .map_or_else(String::new, |at| format!(" {}", text::ago(at, now)));
                    (format!("last {}{when}", run.status), tone)
                });
                body = body.child(kit::schedule(
                    theme,
                    &format!("schedule-{}", auto.id),
                    kit::Schedule {
                        name: &auto.name,
                        on: auto.enabled,
                        words: &text::schedule_words(&auto.schedule_description),
                        detail: &text::schedule_detail(&auto.schedule),
                        next: format!("Next: {next}"),
                        last,
                        prompt: auto.prompt.trim(),
                    },
                ));
            }
            body
        },
    );
    section(
        s,
        theme,
        "schedules",
        Head {
            icon: &icons::CALENDAR,
            title: "Schedules",
            count,
            note: None,
            summary: None,
        },
        None,
        body,
    )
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
            let body = kit::error(
                theme,
                "mailbox-error",
                error,
                Some(move |s: &mut State| s.request(retry.clone())),
            );
            return Some(section(s, theme, "mailbox", mailbox_head(None), None, body));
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
    let mut body = col()
        .w_full()
        .gap(space::XS)
        .child(kit::chip(theme, &mailbox.file))
        .child(
            row()
                .w_full()
                .gap(space::S)
                .child(icons::view(icon, 13.0, color))
                .child(kit::note(theme, &words, color).grow(1.0).min_w(0.0)),
        );
    if let Some(error) = data.error {
        body = body.child(kit::note(theme, error, theme.danger));
    }
    if let Some((about, said, false)) = &s.overview.said
        && about == &bot.id
        && !said.is_empty()
    {
        body = body.child(kit::note(theme, said, theme.fg));
    }
    let mut check = head_button(
        theme,
        "mailbox-check",
        if checking { "Checking…" } else { "Check now" },
        State::check_mailbox,
    );
    if checking {
        check = check.disabled(true).opacity(0.45);
    }
    let failing = mailbox.last_error.is_some();
    Some(section(
        s,
        theme,
        "mailbox",
        mailbox_head(failing.then(|| ("Failing".to_owned(), theme.danger))),
        Some(check),
        body,
    ))
}

fn mailbox_head(note: Option<(String, rune::Color)>) -> Head<'static> {
    Head {
        icon: &icons::MAIL,
        title: "Agent mailbox",
        count: None,
        note,
        summary: None,
    }
}
