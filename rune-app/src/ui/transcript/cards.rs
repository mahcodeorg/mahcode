//! The cards for messages neither the person here nor the bot's own reply wrote.

use rune::{El, Tx, col, row, text};

use crate::model::cards::{Mailbox, QuotaLimit, WorkerReport, readable_quota};
use crate::model::mail::{Peer, SentState};
use crate::model::types::AccessRequest;
use crate::ui::kit::{
    self, Card, Prose, Theme, Tone, avatar, card_title, icons, radius, size, space,
};
use crate::ui::{State, time};

/// A body longer than this is clamped until opened.
const LONG_LINES: usize = 3;
const LONG_CHARS: usize = 240;

/// Whether a text takes more than the clamped height.
fn long(body: &str) -> bool {
    let wrapped: usize = body
        .lines()
        .map(|l| l.chars().count().div_ceil(80).max(1))
        .sum();
    wrapped > LONG_LINES || body.chars().count() > LONG_CHARS
}

/// Opens or closes the card of row `key`, holding the card where it is.
fn toggle(key: &str) -> impl Fn(&mut State, &mut Tx) + Clone + 'static {
    let key = key.to_owned();
    move |s: &mut State, tx: &mut Tx| {
        tx.keep_on_screen(format!("card-{key}"));
        s.toggle(&key);
    }
}

/// Gives a card a clamped body and the footer that opens it, when it is long.
struct Body<'a> {
    theme: &'a Theme,
    tone: Tone,
    key: &'a str,
    open: bool,
}

impl Body<'_> {
    fn put(&self, card: Card, content: El, long: bool, closed: &str, washed: bool) -> Card {
        if !long {
            return card.body(content);
        }
        let surface = Card::surface(self.theme, self.tone, washed);
        let (content, label) = if self.open {
            (content, "Collapse")
        } else {
            (kit::clamped(content, surface), closed)
        };
        card.body(content).footer(kit::footer(
            self.theme,
            self.tone,
            &format!("more-{}", self.key),
            label,
            self.open,
            toggle(self.key),
        ))
    }
}

fn prose(s: &State, theme: &Theme, key: &str, body: &str, breaks: bool) -> El {
    let narrow = s.drawer.window_width() < crate::ui::NARROW;
    kit::markdown_decorated::<State>(
        theme,
        key,
        body,
        Prose { card: true, breaks },
        kit::alt_text(theme),
        |document| crate::ui::copy::code_buttons(s, theme, key, narrow, document),
    )
}

/// A button to the chat behind a card, when it is a bot's.
fn open_chat(s: &State, theme: &Theme, key: &str, session_id: Option<&str>) -> Option<El> {
    let session = session_id?.to_owned();
    let bot = s.bots.iter().find(|b| b.session_id == session)?;
    let label = format!("Open {}", bot.name);
    Some(kit::icon_button(
        theme,
        &format!("open-{key}"),
        &icons::OPEN,
        &label,
        move |s: &mut State| s.open_session(&session),
    ))
}

fn outcome_tone(outcome: &str) -> Tone {
    match outcome {
        "completed" => Tone::Success,
        "faulted" | "failed" | "error" => Tone::Danger,
        "running" => Tone::Working,
        o if o.starts_with("needs input") => Tone::Attention,
        _ => Tone::Neutral,
    }
}

pub fn worker(
    s: &State,
    theme: &Theme,
    key: &str,
    report: &WorkerReport,
    at: &str,
    open: bool,
) -> El {
    let tone = Tone::Worker;
    let mut card = Card::new()
        .lead(kit::badge(theme, tone, Some(&icons::BOT), "Worker"))
        .lead(card_title(theme, &report.title))
        .lead(kit::chip(theme, &report.short_id));
    if let Some(workspace) = &report.workspace {
        card = card.lead(kit::chip(theme, workspace));
    }
    card = card
        .trail(kit::status(
            theme,
            outcome_tone(&report.outcome),
            &report.outcome,
        ))
        .trail(kit::stamp(theme, &time::clock(at)));
    if let Some(button) = open_chat(s, theme, key, Some(&report.session_id)) {
        card = card.trail(button);
    }
    if !report.body.is_empty() {
        let body = readable_quota(&report.body, time::moment);
        let body_long = long(&body);
        let content = prose(s, theme, key, &body, false);
        let shell = Body {
            theme,
            tone,
            key,
            open,
        };
        card = shell.put(card, content, body_long, "Show full report", false);
    }
    card.build(theme, tone).key(format!("card-{key}"))
}

pub fn ping(
    s: &State,
    theme: &Theme,
    key: &str,
    name: &str,
    body: &str,
    at: &str,
    open: bool,
) -> El {
    let tone = Tone::Unread;
    let mut card = Card::new()
        .lead(kit::badge(
            theme,
            tone,
            Some(&icons::CALENDAR),
            "Scheduled ping",
        ))
        .lead(card_title(theme, name))
        .trail(kit::stamp(theme, &time::clock(at)));
    if !body.is_empty() {
        let shell = Body {
            theme,
            tone,
            key,
            open,
        };
        let content = prose(s, theme, key, body, false);
        card = shell.put(card, content, long(body), "Show full prompt", false);
    }
    card.build(theme, tone).key(format!("card-{key}"))
}

#[allow(clippy::too_many_arguments)]
pub fn origin(
    s: &State,
    theme: &Theme,
    key: &str,
    (badge, title, task): (&str, &str, bool),
    session_id: Option<&str>,
    body: &str,
    at: &str,
    open: bool,
) -> El {
    let tone = Tone::Accent;
    let icon = if task { &icons::BOT } else { &icons::MESSAGE };
    let mut card = Card::new()
        .lead(kit::badge(theme, tone, Some(icon), badge))
        .lead(card_title(theme, title))
        .trail(kit::stamp(theme, &time::clock(at)));
    if let Some(button) = open_chat(s, theme, key, session_id) {
        card = card.trail(button);
    }
    if !body.is_empty() {
        let shell = Body {
            theme,
            tone,
            key,
            open,
        };
        let content = prose(s, theme, key, body, false);
        card = shell.put(card, content, long(body), "Show full message", false);
    }
    card.build(theme, tone).key(format!("card-{key}"))
}

/// An envelope: mail from a bot, or to one.
#[allow(clippy::too_many_arguments)]
pub fn mail(
    s: &State,
    theme: &Theme,
    key: &str,
    peer: &Peer,
    (body, keep_breaks): (&str, bool),
    at: &str,
    sent: Option<&SentState>,
    open: bool,
) -> El {
    let (tone, icon, direction) = match sent {
        Some(SentState::Failed(_)) => (Tone::Danger, &icons::PLANE, "To"),
        Some(_) => (Tone::Unread, &icons::PLANE, "To"),
        None => (Tone::Accent, &icons::MAIL, "From"),
    };
    let face = avatar::Face {
        name: &peer.name,
        icon: &peer.icon,
        color: &peer.color,
        mood: avatar::Mood::Idle,
        lively: false,
    };
    let mut under = time::clock(at);
    if let Some(state) = sent {
        let word = match state {
            SentState::Sending => "Sending…",
            SentState::Sent => "Sent",
            SentState::Failed(_) => "Not delivered",
            SentState::Unconfirmed => "Not confirmed",
        };
        under = format!("{under}  ·  {word}");
    }
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            row()
                .w_full()
                .gap(space::XS)
                .child(
                    text(direction)
                        .font(theme.text(size::UI, 400.0))
                        .color(theme.muted),
                )
                .child(card_title(theme, &peer.name)),
        )
        .child(kit::stamp(theme, &under));
    let mut card = Card::new()
        .washed()
        .lead(icons::view(icon, 16.0, theme.shades(tone).ink))
        .lead(avatar::view(face, 32.0, theme))
        .lead(names);
    if let Some(button) = open_chat(s, theme, key, peer.session_id.as_deref()) {
        card = card.trail(button);
    }
    let mut content = col().w_full().gap(space::S);
    if let Some(SentState::Failed(reason)) = sent {
        content = content.child(
            text(reason.clone())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.danger)
                .wrap()
                .selectable(true)
                .selection_color(theme.selection),
        );
    }
    let content = content.child(prose(s, theme, key, body, keep_breaks));
    let shell = Body {
        theme,
        tone,
        key,
        open,
    };
    shell
        .put(card, content, long(body), "Show full letter", true)
        .build(theme, tone)
        .key(format!("card-{key}"))
}

pub fn mailbox(theme: &Theme, key: &str, mail: &Mailbox, at: &str, open: bool) -> El {
    let tone = Tone::Unread;
    let card = Card::new()
        .lead(kit::badge(theme, tone, Some(&icons::MAIL), "Agent mailbox"))
        .lead(card_title(theme, &mail.file))
        .lead(kit::stamp(theme, &mail.branch))
        .trail(kit::stamp(theme, &time::clock(at)));
    let quiet = |line: &str, color| {
        text(line.to_owned())
            .font(theme.text(size::SMALL, 400.0))
            .color(color)
            .wrap()
    };
    // Untrusted text, so it stays plain.
    let plain = |line: &str, color| {
        text(line.to_owned())
            .font(theme.text(size::CARD, 400.0))
            .color(color)
            .wrap()
            .selectable(true)
            .selection_color(theme.selection)
    };
    let content = if open || mail.entries.is_empty() {
        col().w_full().child(plain(&mail.body, theme.muted))
    } else {
        let mut list = col().w_full().gap(space::M);
        for entry in &mail.entries {
            let mut one = col()
                .w_full()
                .gap(space::XS)
                .child(quiet(&entry.from, theme.faint));
            if entry.rewrote {
                one = one.child(quiet(
                    "Also changed or removed existing text.",
                    theme.danger,
                ));
            }
            list = list.child(
                one.child(
                    col()
                        .w_full()
                        .pl(space::M)
                        .border_sides([0.0, 0.0, 0.0, 2.0], theme.border)
                        .child(plain(entry.text.trim(), theme.chat_fg)),
                ),
            );
        }
        list
    };
    let mut card = card.body(content);
    if !mail.entries.is_empty() {
        let label = if open {
            "Show entries only"
        } else {
            "Show what the bot received"
        };
        card = card.footer(kit::footer(
            theme,
            tone,
            &format!("more-{key}"),
            label,
            open,
            toggle(key),
        ));
    }
    card.build(theme, tone).key(format!("card-{key}"))
}

pub fn quota(theme: &Theme, key: &str, limit: &QuotaLimit, open: bool) -> El {
    let tone = Tone::Warn;
    let resets = limit.resets_at.as_deref();
    let mut card = Card::new().lead(kit::badge(theme, tone, Some(&icons::CLOCK), &limit.badge()));
    if let Some(at) = resets {
        let header = format!("Resets {} · {}", time::moment(at), time::countdown(at));
        card = card.trail(kit::stamp(theme, &header));
    }
    let resume = limit.resume_stamp().map(time::moment);
    let schedule = match (limit.auto_resume_scheduled, resume, resets) {
        (true, Some(when), _) => format!(
            "Wake-up scheduled for {when} — the bot will resume automatically after the quota resets."
        ),
        (_, _, Some(at)) => format!("Quota resets at {}.", time::moment(at)),
        _ => "Waiting for quota to reset.".into(),
    };
    let line = |s: String, weight, color| {
        text(s)
            .font(theme.text(size::UI, weight))
            .color(color)
            .wrap()
            .selectable(true)
            .selection_color(theme.selection)
    };
    let mut content = col()
        .w_full()
        .gap(space::S)
        .child(line(schedule, 600.0, theme.fg))
        .child(line(
            "You can still send follow-up messages — they'll be queued and delivered when the quota resets."
                .into(),
            400.0,
            theme.muted,
        ));
    let raw = limit.raw_message.trim();
    if !raw.is_empty() {
        if open {
            content = content.child(
                text(raw.to_owned())
                    .font(theme.mono(size::SMALL))
                    .color(theme.muted)
                    .wrap()
                    .selectable(true)
                    .selection_color(theme.selection),
            );
        }
        let label = if open {
            "Hide provider message"
        } else {
            "Show provider message"
        };
        card = card.footer(kit::footer(
            theme,
            tone,
            &format!("more-{key}"),
            label,
            open,
            toggle(key),
        ));
    }
    card.body(content)
        .build(theme, tone)
        .key(format!("card-{key}"))
}

/// A background worker's report or a watchdog note from the daemon.
pub fn note(
    s: &State,
    theme: &Theme,
    key: &str,
    title: &str,
    body: &str,
    failed: bool,
    open: bool,
) -> El {
    let tone = if failed { Tone::Danger } else { Tone::Neutral };
    let card = Card::new().lead(card_title(theme, title));
    let shell = Body {
        theme,
        tone,
        key,
        open,
    };
    let content = prose(s, theme, key, body, false);
    shell
        .put(card, content, long(body), "Show full note", false)
        .build(theme, tone)
        .key(format!("card-{key}"))
}

/// A folder a personal bot asked for. Shown here; it is answered in the web app.
pub fn access(s: &State, theme: &Theme, request: &AccessRequest) -> El {
    let (tone, outcome) = match request.status.as_str() {
        "pending" => (Tone::Accent, "Waiting for your answer"),
        "allowed" => (Tone::Success, "Allowed"),
        "read_only" => (Tone::Success, "Allowed: read only"),
        "denied" => (Tone::Neutral, "Denied"),
        "expired" => (Tone::Neutral, "Not answered in time"),
        _ => (Tone::Neutral, "Not given: the folder changed"),
    };
    let name = s.bot().map_or("The bot", |b| b.name.as_str());
    let path = text(request.path.clone())
        .font(theme.mono(size::SMALL))
        .color(theme.fg)
        .wrap()
        .selectable(true)
        .selection_color(theme.selection);
    let wants = if request.write {
        "Wants: read and change"
    } else {
        "Wants: read only"
    };
    let pending = request.status == "pending";
    let card = Card::new()
        .lead(kit::badge(
            theme,
            tone,
            Some(&icons::FOLDER),
            "Folder access",
        ))
        .lead(card_title(theme, &format!("{name} asks to use a folder")))
        .trail(kit::status(theme, tone, outcome));
    let mut content = col().w_full().gap(space::S).child(
        col()
            .w_full()
            .px(space::M)
            .py(space::S)
            .gap(space::S)
            .radius(radius::M)
            .fill(theme.raised)
            .child(path)
            .child(row().child(kit::chip(theme, wants))),
    );
    if pending {
        let reason = if request.reason.is_empty() {
            "Its reason is hidden while the chat is private.".to_owned()
        } else {
            format!("{name} says: {}", request.reason)
        };
        content = content.child(
            text(reason)
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .wrap()
                .selectable(true)
                .selection_color(theme.selection),
        );
        content = content.child(kit::meta_line(
            theme,
            &icons::CLOCK,
            "Answer it in the web app",
            theme.faint,
        ));
    }
    card.body(content).build(theme, tone)
}
