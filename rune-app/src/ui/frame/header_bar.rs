//! The bar across the top of a wide window, as `shell/HeaderBar.tsx`: a button to fold the left
//! menu and the title. The right side has the telemetry ring; the review panel is not there yet (the web app's
//! button there is not the bot overview). A button is there only when what it opens exists.

use rune::{El, col, el, row, text};

use crate::ui::kit::{self, Theme, icons, size};
use crate::ui::{ActivePage, State, telemetry};

/// Height of the bar (`h-10`).
pub const HEIGHT: f32 = 40.0;

/// What the bar says.
pub struct Bar<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub sidebar_open: bool,
    /// Room to leave on the left for the window's own buttons, and the bar's height there.
    pub inset: f32,
    pub top_inset: f32,
    pub height: f32,
}

pub fn view(s: &State, theme: &Theme, bar: Bar<'_>) -> El {
    let fold = kit::icon_button(
        theme,
        "show-sidebar",
        &icons::PANEL_LEFT,
        if bar.sidebar_open {
            "Hide sidebar"
        } else {
            "Show sidebar"
        },
        State::toggle_panel_sidebar_open,
    )
    .checked(bar.sidebar_open)
    .no_window_drag();
    let mut names = row().grow(1.0).min_w(0.0).gap(8.0).center_y().child(
        text(bar.title.to_owned())
            .key("header-bar-title")
            .font(theme.text(size::UI, 500.0))
            .color(theme.fg)
            .truncate()
            .max_w(560.0),
    );
    if let Some(subtitle) = bar.subtitle {
        names = names.child(
            text(subtitle.to_owned())
                .font(theme.mono(size::TINY))
                .color(theme.muted)
                .truncate()
                .min_w(0.0),
        );
    }
    let line = row()
        .key("header-bar")
        .w_full()
        .h(bar.height)
        .shrink_by(0.0)
        .pt(bar.top_inset)
        .pl(10.0 + bar.inset)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .window_drag()
        .child(fold)
        .child(names)
        .child(el().grow(1.0))
        .children(telemetry_button(s, theme));
    col().w_full().shrink_by(0.0).child(line)
}

/// The telemetry ring of the chat in front. On its own, so it can move to a tab strip.
pub(in crate::ui) fn telemetry_button(s: &State, theme: &Theme) -> Option<El> {
    let session_id = (s.active_page == ActivePage::Chat)
        .then(|| s.chat_id())
        .flatten()?;
    Some(telemetry::chip(s, theme, &session_id, false).no_window_drag())
}
