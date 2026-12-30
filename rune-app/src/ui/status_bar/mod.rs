//! Bottom status bar (`ShellStatusBar.tsx`, `StatusBar.tsx`, `StatusBarParts.tsx`).
//! Hidden below 900 px (`WorkspaceView.tsx`) and when `prefs.panels.status_bar_visible` is false.

pub mod replies;
mod state;
mod usage_history;
mod usage_popover;
mod usage_strip;

use rune::{El, el, row, text};

use crate::model::auth::AuthState;
use crate::model::status_bar::{
    QuotaTone, STATUS_BAR_ITEMS, is_item_visible, relay_state_label, relay_tone, session_counts,
};
use crate::ui::State;
use crate::ui::kit::{self, MenuAnchor, MenuEntry, MenuSpec, Theme, icons, size, space};

pub use state::StatusBarState;

pub const DESKTOP_MIN_WIDTH: f32 = 900.0;
pub const HEIGHT: f32 = 24.0;
pub const BAR_KEY: &str = "status-bar";
pub const MENU_KEY: &str = "status-bar-menu";
pub const MENU_W: f32 = 224.0;

/// Whether the bar is on show: wide enough, and not switched off.
fn on_show(s: &State, width: f32) -> bool {
    width >= DESKTOP_MIN_WIDTH && s.sidebar.store.ui_state.prefs.panels.status_bar_visible
}

/// The room the bar (and any wide bottom safe area) takes at the bottom of the window. The bar
/// itself floats over it (see [`view`]), so what changes in the bar never lays the window out again.
pub fn slot(s: &State, width: f32, bottom_inset: f32, keyboard: f32) -> Option<El> {
    if width < DESKTOP_MIN_WIDTH || keyboard > 0.0 {
        return None;
    }
    let h = if s.sidebar.store.ui_state.prefs.panels.status_bar_visible {
        HEIGHT + bottom_inset
    } else {
        bottom_inset
    };
    (h > 0.0).then(|| el().w_full().h(h).shrink_by(0.0))
}

/// The bar, pinned along the bottom edge over [`slot`].
pub fn view(s: &State, theme: &Theme, width: f32) -> Option<El> {
    if !on_show(s, width) || theme.insets.keyboard > 0.0 {
        return None;
    }
    let panels = &s.sidebar.store.ui_state.prefs.panels;
    let hidden = &panels.status_bar_hidden;
    let shown = |id: &str| is_item_visible(hidden, id);

    let mut left = row().gap(space::M).center_y().min_w(0.0);
    if shown("host") {
        let dot_color = if s.online && s.auth == AuthState::Ok {
            theme.success
        } else if !s.online && !s.lost && s.auth == AuthState::Ok {
            theme.warn
        } else {
            theme.danger
        };
        let mut host = row()
            .key("status-bar-host")
            .gap(6.0)
            .center_y()
            .child(kit::dot(dot_color, 6.0))
            .child(
                text(s.active_server_name())
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.muted),
            );
        if let Some((reachable, total)) = s.host_counts() {
            host = host.child(
                text(format!("{reachable}/{total}"))
                    .font(theme.mono(size::TINY))
                    .color(theme.faint),
            );
        }
        left = left.child(host);
    }

    if shown("sessions") {
        let sessions = s.overview.store.sessions().data.unwrap_or(&[]);
        let (working, needs_you) = session_counts(sessions);
        if working > 0 {
            left = left.child(
                row()
                    .key("status-bar-working")
                    .gap(space::XS)
                    .center_y()
                    .child(
                        text("working")
                            .font(theme.text(size::TINY, 400.0))
                            .color(theme.success),
                    )
                    .child(
                        text(working.to_string())
                            .font(theme.mono(size::TINY))
                            .color(theme.success),
                    ),
            );
        }
        if needs_you > 0 {
            left = left.child(
                row()
                    .key("status-bar-needs-you")
                    .gap(space::XS)
                    .center_y()
                    .child(
                        text("needs you")
                            .font(theme.text(size::TINY, 400.0))
                            .color(theme.warn),
                    )
                    .child(
                        text(needs_you.to_string())
                            .font(theme.mono(size::TINY))
                            .color(theme.warn),
                    ),
            );
        }
    }

    let mut right = row().gap(space::M).center_y().shrink_by(0.0);
    if shown("quota")
        && let Some(overview) = &s.app_settings.usage_overview
        && !overview.providers.is_empty()
    {
        right = right.child(usage_strip::view(
            s,
            theme,
            overview,
            &s.sidebar.store.ui_state.prefs.usage,
        ));
    }

    if shown("processes") && s.status_bar.running_processes() > 0 {
        right = right.child(
            row()
                .key("status-bar-processes")
                .gap(space::XS)
                .center_y()
                .child(
                    text("processes")
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.working),
                )
                .child(
                    text(s.status_bar.running_processes().to_string())
                        .font(theme.mono(size::TINY))
                        .color(theme.working),
                ),
        );
    }

    if shown("relay")
        && let Some(relay) = &s.status_bar.relay
        && relay.state != "disabled"
    {
        let color = match relay_tone(&relay.state) {
            QuotaTone::Ok => theme.success,
            QuotaTone::Warn => theme.warn,
            QuotaTone::Danger => theme.danger,
        };
        right = right.child(
            row()
                .key("status-bar-relay")
                .gap(space::XS)
                .center_y()
                .child(
                    text("relay")
                        .font(theme.text(size::TINY, 400.0))
                        .color(color),
                )
                .child(
                    text(relay_state_label(relay).to_owned())
                        .font(theme.text(size::TINY, 400.0))
                        .color(color),
                ),
        );
    }

    if shown("branch")
        && let Some(ws) = s.active_workspace()
        && let Some(git) = &ws.git
        && let Some(branch) = &git.branch
        && !branch.is_empty()
    {
        let mut label = branch.clone();
        if git.ahead > 0 {
            label.push_str(&format!(" ↑{}", git.ahead));
        }
        if git.behind > 0 {
            label.push_str(&format!(" ↓{}", git.behind));
        }
        if git.dirty_files > 0 {
            label.push_str(&format!(" ●{}", git.dirty_files));
        }
        right = right.child(
            row()
                .key("status-bar-branch")
                .child(text(label).font(theme.mono(size::TINY)).color(theme.muted)),
        );
    }

    if shown("version")
        && let Some(health) = &s.health
        && !health.version.is_empty()
    {
        right = right.child(
            row().key("status-bar-version").child(
                text(format!("v{}", health.version))
                    .font(theme.mono(size::TINY))
                    .color(theme.muted),
            ),
        );
    }

    Some(
        row()
            .key(BAR_KEY)
            .pin(Some(0.0), None, Some(0.0), Some(theme.insets.bottom))
            .h(HEIGHT)
            .pl(space::M + theme.insets.left)
            .pr(space::M + theme.insets.right)
            .gap(space::M)
            .center_y()
            .justify_between()
            .fill(theme.panel)
            .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
            .on_secondary_press(|st: &mut State, _, _| st.open_status_bar_menu())
            .child(left)
            .child(right),
    )
}

/// What the bar floats over the window. Below 900 px, or with the bar switched off, nothing:
/// the flags can outlive a resize, so they are looked at here and not only when they are set.
pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32, narrow: bool) -> Vec<El> {
    let mut out = Vec::new();
    if width < DESKTOP_MIN_WIDTH || !s.sidebar.store.ui_state.prefs.panels.status_bar_visible {
        return out;
    }
    {
        if s.status_bar.context_menu_open {
            let hidden = &s.sidebar.store.ui_state.prefs.panels.status_bar_hidden;
            let mut entries = vec![MenuEntry::label("Status bar items")];
            for item in STATUS_BAR_ITEMS {
                let id = item.id;
                let checked = is_item_visible(hidden, id);
                let mut entry = MenuEntry::item(
                    format!("status-bar-menu-{id}"),
                    item.label,
                    None,
                    move |st: &mut State, _| st.toggle_status_bar_item_from_menu(id),
                );
                if checked {
                    entry = entry.trail(icons::view(&icons::TICK, 13.0, theme.fg));
                }
                entries.push(entry);
            }
            out.push(kit::menu(
                theme,
                MenuSpec {
                    key: MENU_KEY,
                    label: "Status bar items",
                    anchor: MenuAnchor::KeyEnd(BAR_KEY.to_owned()),
                    width: MENU_W,
                },
                entries,
                |st: &mut State, _| st.close_status_bar_menu(),
            ));
        }
        out.extend(usage_popover::view(s, theme, width, height));
    }
    if let Some(hist) = usage_history::view(s, theme, width, height, narrow) {
        out.push(hist);
    }
    out
}
