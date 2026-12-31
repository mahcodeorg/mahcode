//! The phone chat's bar, as `session/MobileSessionHeader.tsx`: a menu button (or a back arrow
//! for a session that belongs to a bot), the picture with a status dot, the title, a status
//! line and, on the right, buttons 44 points wide.

use rune::{Color, El, Icon, Tx, col, el, row, text};

use crate::ui::State;
use crate::ui::kit::{Theme, focusable, icons, radius, size, space};
use crate::ui::overview;

/// Height of the bar (`h-14`).
pub const HEIGHT: f32 = 56.0;
/// A finger-sized button.
pub const TOUCH: f32 = 44.0;

/// What the chat is doing, in the status line and the dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Working,
    Compacting,
    Waiting,
}

impl Phase {
    pub fn of(compacting: bool, asking: bool, running: bool) -> Phase {
        if compacting {
            Phase::Compacting
        } else if asking {
            Phase::Waiting
        } else if running {
            Phase::Working
        } else {
            Phase::Idle
        }
    }

    fn word(self) -> &'static str {
        match self {
            Phase::Idle => "Idle",
            Phase::Working => "Working",
            Phase::Compacting => "Compacting",
            Phase::Waiting => "Waiting for you",
        }
    }
}

/// The button at the left.
pub enum Lead {
    /// Opens the drawer.
    Menu,
    /// Goes back to the bot the session belongs to.
    Back {
        label: String,
        on_press: fn(&mut State),
    },
}

/// What the bar shows.
pub struct Bar<'a> {
    pub lead: Lead,
    pub title: &'a str,
    /// Who it is about and what they are doing; `None` where there is nobody yet.
    pub identity: Option<Identity>,
    pub trailing: Vec<El>,
}

/// The picture, the dot and the status line.
pub struct Identity {
    /// The bot's picture, or `None` for a session without a bot.
    pub picture: Option<El>,
    pub phase: Phase,
    /// Elapsed time of the turn or the compaction, in the status line.
    pub elapsed: Option<String>,
    /// Running subagents.
    pub agents: usize,
    /// The automation that started the session, id and name.
    pub run_of: Option<(String, String)>,
    /// The session whose live compaction the status line opens.
    pub compaction: Option<String>,
    /// A bot's chat: pressing its picture and name opens the overview.
    pub opens: Option<(String, overview::Place)>,
}

/// A 44-point button with an icon.
pub fn touch_button<M>(
    theme: &Theme,
    key: &str,
    icon: &'static Icon,
    label: &str,
    on_press: impl rune::IntoPressHandler<M>,
) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .size(TOUCH, TOUCH)
        .shrink_by(0.0)
        .radius(radius::L)
        .center()
        .role("button")
        .label(label.to_owned())
        .hover_fill(theme.raised)
        .on_press(on_press)
        .child(icons::view(icon, 20.0, theme.muted))
}

fn dot(theme: &Theme, phase: Phase) -> El {
    // The dot differs in fill as well as colour; the status line always names the state.
    let ring = theme.panel;
    let (fill, hollow) = match phase {
        Phase::Idle => (theme.faint, true),
        Phase::Working => (theme.working, false),
        Phase::Compacting => (theme.accent, false),
        Phase::Waiting => (theme.attention, false),
    };
    let mut dot = el()
        .key("phone-status-dot")
        .size(12.0, 12.0)
        .radius(6.0)
        .border(2.0, if hollow { fill } else { ring })
        .fill(if hollow { ring } else { fill });
    if !hollow {
        dot = dot.border(2.0, ring);
    }
    dot.pin(None, None, Some(-2.0), Some(-2.0))
}

fn status_color(theme: &Theme, phase: Phase) -> Color {
    match phase {
        Phase::Idle => theme.muted,
        Phase::Working | Phase::Compacting => theme.accent,
        Phase::Waiting => theme.working,
    }
}

pub fn view(theme: &Theme, bar: Bar<'_>) -> El {
    let lead = match bar.lead {
        Lead::Menu => touch_button(
            theme,
            "menu",
            &icons::MENU,
            "Open menu",
            |st: &mut State, tx: &mut Tx| st.open_drawer(tx),
        ),
        Lead::Back { label, on_press } => {
            touch_button(theme, "session-back", &icons::BACK, &label, on_press)
        }
    };
    let mut names = col().grow(1.0).min_w(0.0).child(
        text(bar.title.to_owned())
            .key("phone-title")
            .font(theme.text(15.0, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    let mut line = row()
        .key("phone-head")
        .w_full()
        .h(HEIGHT)
        .shrink_by(0.0)
        .px(space::XS)
        .gap(space::S)
        .center_y()
        .child(lead);
    let mut opens = None;
    let mut picture_box = None;
    if let Some(who) = bar.identity {
        let picture = who.picture.unwrap_or_else(|| {
            row()
                .size(36.0, 36.0)
                .radius(radius::L)
                .center()
                .fill(theme.fg.alpha(0.06))
                .child(icons::view(&icons::MESSAGE, 18.0, theme.muted))
        });
        picture_box = Some(
            col()
                .key("phone-identity")
                .size(36.0, 36.0)
                .shrink_by(0.0)
                .child(picture)
                .child(dot(theme, who.phase)),
        );
        let mut status = who.phase.word().to_owned();
        if let Some(elapsed) = who.elapsed {
            status.push(' ');
            status.push_str(&elapsed);
        }
        if who.phase == Phase::Working && who.agents > 0 {
            let plural = if who.agents > 1 { "s" } else { "" };
            status.push_str(&format!(" · {} agent{plural}", who.agents));
        }
        let weight = if who.phase == Phase::Waiting {
            500.0
        } else {
            400.0
        };
        let words = text(status)
            .key("phone-status")
            .font(theme.text(size::SMALL, weight))
            .font_features([(*b"tnum", 1)])
            .color(status_color(theme, who.phase))
            .truncate();
        let words = match who.compaction {
            Some(session) if who.phase == Phase::Compacting => focusable(row(), theme)
                .key("phone-compaction")
                .min_w(0.0)
                .role("button")
                .label("Inspect live compaction")
                .on_press(move |s: &mut State| {
                    s.open_compaction_live_from(&session, Some("phone-compaction"));
                })
                .child(words),
            _ => words,
        };
        let mut status_line = row().w_full().min_w(0.0).gap(6.0).child(words);
        if let Some((id, name)) = who.run_of {
            status_line = status_line.child(
                focusable(row(), theme)
                    .key("phone-run-of")
                    .min_w(0.0)
                    .gap(4.0)
                    .center_y()
                    .role("button")
                    .label(format!("Run of {name}"))
                    .on_press(move |s: &mut State| s.open_run_automation(&id))
                    .child(icons::view(&icons::CALENDAR, 12.0, theme.muted))
                    .child(
                        text(format!("Run of {name}"))
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .truncate()
                            .min_w(0.0),
                    ),
            );
        }
        names = names.child(status_line);
        opens = who.opens;
    }
    match opens {
        Some((label, place)) => {
            line = line.child(
                focusable(row(), theme)
                    .key("phone-open-overview")
                    .grow(1.0)
                    .min_w(0.0)
                    .h(TOUCH)
                    .gap(space::S)
                    .center_y()
                    .radius(radius::L)
                    .role("button")
                    .label(label)
                    .on_press(move |s: &mut State| s.set_overview_open(place, true))
                    .children(picture_box)
                    .child(names),
            );
        }
        None => line = line.children(picture_box).child(names),
    }
    let bar = line.children(bar.trailing);
    col()
        .w_full()
        .shrink_by(0.0)
        .pt(theme.insets.strip_top)
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(bar)
}
