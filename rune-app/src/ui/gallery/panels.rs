//! The parts a side panel is made of, and the dialogs, in their states.

use rune::{El, col, row, text};

use super::{Gallery, section, toggle};
use crate::ui::kit::{
    self, Confirm, Dialog, Entry, Head, Look, Meter, Profile, Schedule, Theme, Tone, avatar, icons,
    space,
};

/// A section of the panel holding `body`, folded by its header. `key` is also its entry in the
/// set of toggled samples: they start open.
fn folding(g: &Gallery, theme: &Theme, key: &'static str, head: Head<'_>, body: El) -> El {
    kit::section(
        theme,
        key,
        head,
        None,
        !g.open.contains(key),
        toggle(key),
        body,
    )
}

fn head<'a>(icon: &'static rune::Icon, title: &'a str) -> Head<'a> {
    Head {
        icon,
        title,
        count: None,
        extra: None,
        note: None,
        summary: None,
    }
}

fn profile(theme: &Theme) -> El {
    let face = avatar::Face {
        name: "Ada",
        icon: "avatar:201",
        color: "",
        mood: avatar::Mood::Idle,
        lively: false,
    };
    kit::card(theme).padding(space::M).child(kit::profile(
        theme,
        Profile {
            picture: avatar::view(face, 56.0, theme),
            name: "Ada",
            description: "Keeps the example project tidy and reports what changed overnight",
            status: ("idle", Tone::Neutral),
            aside: Some("Example · Model".into()),
        },
    ))
}

fn facts(g: &Gallery, theme: &Theme) -> El {
    let body = col()
        .w_full()
        .gap(space::XS)
        .child(kit::meter(
            theme,
            Meter {
                label: "Context",
                mark: None,
                aside: None,
                figure: "26k / 200k",
                figure_color: theme.fg,
                fraction: Some(0.13),
                color: theme.accent,
            },
        ))
        .child(row().w_full().justify_end().child(kit::small_button(
            theme,
            "g-compact",
            Some(&icons::COMPACT),
            "Compact now",
            Look::Quiet,
            |_: &mut Gallery| {},
        )))
        .child(kit::info_row(
            theme,
            &icons::CHIP,
            "Model",
            "Example · Model",
            theme.muted,
        ))
        .child(kit::info_row(
            theme,
            &icons::UNLOCK,
            "Unlocked: reaches your files",
            "",
            theme.shades(Tone::Warn).ink,
        ));
    let head = Head {
        note: Some(("13%".into(), theme.faint)),
        ..head(&icons::GAUGE, "Context")
    };
    folding(g, theme, "g-facts", head, body)
}

fn entries(g: &Gallery, theme: &Theme) -> El {
    let stop = kit::icon_button(theme, "g-stop", &icons::STOP, "Stop", |_: &mut Gallery| {});
    let row_of = |title, dot, state: &str, selected| Entry {
        dot,
        title,
        title_color: theme.fg,
        detail: Some("Model · 3h ago · example-project".into()),
        trailing: Some(
            text(state.to_owned())
                .font(theme.text(kit::size::TINY, 500.0))
                .color(theme.faint),
        ),
        selected,
        live: kit::EntryLive::default(),
    };
    let body = col()
        .w_full()
        .child(kit::entry(
            theme,
            "g-entry-run",
            row_of(
                "A running session with a title too long to fit on its line",
                theme.accent,
                "running",
                false,
            ),
            Some(|_: &mut Gallery| {}),
            Some(stop),
        ))
        .child(kit::entry(
            theme,
            "g-entry-done",
            row_of("A finished session", theme.success, "completed", true),
            Some(|_: &mut Gallery| {}),
            None,
        ));
    let head = Head {
        count: Some(("2".into(), Tone::Neutral)),
        note: Some(("1 running".into(), theme.accent)),
        ..head(&icons::MESSAGE, "List entries")
    };
    folding(g, theme, "g-entries", head, body)
}

fn schedules(g: &Gallery, theme: &Theme) -> El {
    let item = |name, on, last: Option<(String, Tone)>| Schedule {
        name,
        on,
        words: "At 09:00, Monday to Friday (Europe/London)",
        detail: "0 9 * * 1-5 · Europe/London",
        next: "Next: Jan 4, 09:00".into(),
        last,
        prompt: "Look at the example project and write down what changed since yesterday.",
    };
    let body = col()
        .w_full()
        .gap(space::S)
        .child(kit::schedule(
            theme,
            "g-schedule-on",
            item(
                "Morning report",
                true,
                Some(("last succeeded 1d ago".into(), Tone::Success)),
            ),
        ))
        .child(kit::schedule(
            theme,
            "g-schedule-off",
            item(
                "A paused one",
                false,
                Some(("last failed 2d ago".into(), Tone::Danger)),
            ),
        ));
    folding(
        g,
        theme,
        "g-schedules",
        head(&icons::CLOCK, "Schedules"),
        body,
    )
}

fn states(g: &Gallery, theme: &Theme) -> El {
    let body = col()
        .w_full()
        .gap(space::S)
        .child(kit::skeleton(theme, 3, false))
        .child(kit::note(theme, "Nothing here yet.", theme.faint))
        .child(kit::error(
            theme,
            "g-error",
            "Couldn’t load: the server did not answer.",
            Some(|_: &mut Gallery| {}),
        ));
    let head = Head {
        summary: Some((
            "A line under the header, for a note too long to sit beside the title".into(),
            theme.danger,
        )),
        ..head(&icons::PLUG, "States")
    };
    folding(g, theme, "g-states", head, body)
}

pub(super) fn view(g: &Gallery, theme: &Theme) -> El {
    let bar = kit::title_bar(
        theme,
        Some(kit::icon_button(
            theme,
            "g-bar-back",
            &icons::BACK,
            "Back",
            |_: &mut Gallery| {},
        )),
        "A title bar",
        Some(("with its second line".into(), theme.faint)),
        vec![kit::icon_button(
            theme,
            "g-bar-refresh",
            &icons::REFRESH,
            "Refresh",
            |_: &mut Gallery| {},
        )],
    );
    let dialogs = row()
        .w_full()
        .gap(space::S)
        .child(kit::small_button(
            theme,
            "g-dialog-open",
            None,
            "Open a dialog",
            Look::Quiet,
            toggle("g-dialog"),
        ))
        .child(kit::small_button(
            theme,
            "g-confirm-open",
            Some(&icons::TRASH),
            "Ask before deleting",
            Look::Danger,
            toggle("g-confirm"),
        ));
    let panel = col()
        .w_full()
        .max_w(360.0)
        .gap(space::S)
        .child(bar)
        .child(profile(theme))
        .child(facts(g, theme))
        .child(entries(g, theme))
        .child(schedules(g, theme))
        .child(states(g, theme));
    section(theme, "Side panel and dialogs", vec![dialogs, panel])
}

fn close(key: &'static str) -> impl Fn(&mut Gallery) + Clone + 'static {
    move |g: &mut Gallery| {
        g.open.remove(key);
    }
}

/// Whichever dialog is open. It goes last among the window's children.
pub(super) fn dialogs(g: &Gallery, theme: &Theme) -> Option<El> {
    if g.open.contains("g-dialog") {
        let body = col()
            .w_full()
            .px(space::L)
            .pb(space::L)
            .child(kit::search_field(
                theme,
                kit::Search {
                    key: "g-filter",
                    value: &g.filter,
                    placeholder: "Filter the list...",
                    autofocus: false,
                },
                |g: &mut Gallery| &mut g.filter,
                |_, _| {},
            ));
        return Some(kit::dialog(
            theme,
            Dialog {
                key: "g-dialog-box",
                title: "A dialog",
                subtitle: Some("Escape or a press outside closes it".into()),
                width: 480.0,
                body,
                footer: None,
            },
            close("g-dialog"),
        ));
    }
    g.open.contains("g-confirm").then(|| {
        kit::confirm(
            theme,
            Confirm {
                key: "g-confirm-box",
                title: "Delete session?",
                message: "The example and its history will be permanently deleted.".into(),
                confirm: "Delete",
                busy: false,
                error: None,
            },
            close("g-confirm"),
            toggle("g-confirm"),
        )
    })
}
