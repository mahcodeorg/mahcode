//! Server switcher button at the top of the sidebar and its dropdown menu.

use rune::{El, Tx, col, row, text};

use super::super::State;
use super::super::kit::{
    self, MenuAnchor, MenuEntry, MenuSpec, Theme, focusable, icons, radius, size, space,
};
use crate::model::server_rows::{RowStatus, server_rows};

pub const BAR_KEY: &str = "server-bar";
pub const MENU_KEY: &str = "server-menu";
pub const MENU_WIDTH: f32 = 264.0;

const MACOS: bool = cfg!(target_os = "macos");

pub fn shortcut_label(n: u8) -> String {
    if MACOS {
        format!("⌘{n}")
    } else {
        format!("Ctrl+{n}")
    }
}

/// 6px status dot; pulses `warn` while connecting (respecting `reduced_motion`).
pub fn status_dot(
    key: impl Into<String>,
    status: RowStatus,
    connecting: bool,
    theme: &Theme,
    reduced_motion: bool,
) -> El {
    let effective = if connecting {
        RowStatus::Connecting
    } else {
        status
    };
    let (color, active) = match effective {
        RowStatus::Connected => (theme.success, false),
        RowStatus::Connecting => (theme.warn, true),
        RowStatus::Error => (theme.danger, false),
        RowStatus::Idle => (theme.faint, false),
    };
    kit::pulse_dot(key, 6.0, color, active, reduced_motion)
}

/// "Local" or "Relay" badge matching the web app's `ConnectionKindBadge`.
pub fn kind_badge(theme: &Theme, relay: bool) -> El {
    if relay {
        row()
            .h(18.0)
            .px(6.0)
            .py(2.0)
            .shrink_by(0.0)
            .center_y()
            .radius(radius::S)
            .fill(theme.accent.alpha(0.12))
            .label("via relay")
            .child(
                text("Relay")
                    .font(theme.text(size::MICRO, 500.0))
                    .color(theme.accent),
            )
    } else {
        row()
            .h(18.0)
            .px(6.0)
            .py(2.0)
            .shrink_by(0.0)
            .center_y()
            .radius(radius::S)
            .fill(theme.canvas.alpha(0.7))
            .border(1.0, theme.border.alpha(0.7))
            .child(
                text("Local")
                    .font(theme.text(size::MICRO, 500.0))
                    .color(theme.muted),
            )
    }
}

/// Full-width server switcher button with 8px outer padding (left, right, top).
pub fn view(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> El {
    let rows = server_rows(s);
    let Some(active) = rows.iter().find(|r| r.active).or_else(|| rows.first()) else {
        return col();
    };
    let connecting = s.connecting_to.is_some();
    // Not by input kind: growing on the first touch would move the list under the finger.
    let h = if narrow { 38.0 } else { 32.0 };
    let button = focusable(row(), theme)
        .key(BAR_KEY)
        .w_full()
        .h(h)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(radius::M)
        .fill(theme.raised.alpha(0.6))
        .border(1.0, theme.border)
        .hover_fill(theme.raised)
        .role("button")
        .label(format!("All servers · {}", active.name))
        .on_press(|st: &mut State| st.toggle_server_menu())
        .child(status_dot(
            "server-bar-dot",
            active.status,
            connecting,
            theme,
            reduced_motion,
        ))
        .child(
            text(active.name.clone())
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(kind_badge(theme, active.relay))
        .child(icons::view(&icons::CHEVRONS_UP_DOWN, 14.0, theme.faint));
    col()
        .key("server-bar-wrap")
        .w_full()
        .px(space::S)
        .pt(space::S)
        .child(button)
}

/// Dropdown menu anchored under the server bar button.
pub fn menu_overlay(s: &State, theme: &Theme, reduced_motion: bool) -> Option<El> {
    if !s.servers_ui.menu_open {
        return None;
    }
    let rows = server_rows(s);
    let mut entries: Vec<MenuEntry<State>> = Vec::with_capacity(rows.len() + 4);
    entries.push(MenuEntry::label("Servers"));

    for (idx, srv) in rows.iter().enumerate() {
        let is_connecting =
            s.connecting_to.as_deref() == Some(srv.id.as_str()) && !srv.id.is_empty();
        let dot = status_dot(
            format!("server-menu-dot-{idx}"),
            srv.status,
            is_connecting,
            theme,
            reduced_motion,
        );
        let mut trail = row().gap(6.0).center_y().shrink_by(0.0);
        trail = trail.child(kind_badge(theme, srv.relay));
        if let Some(n) = srv.shortcut {
            trail = trail.child(
                text(shortcut_label(n))
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.faint),
            );
        }
        if srv.active {
            trail = trail.child(icons::view(&icons::TICK, 14.0, theme.muted));
        }

        let id = srv.id.clone();
        let active = srv.active;
        let key = if srv.id.is_empty() {
            "server-menu-ephemeral".to_owned()
        } else {
            format!("server-menu-item-{}", srv.id)
        };
        entries.push(
            MenuEntry::item(
                key,
                srv.name.clone(),
                None,
                move |st: &mut State, tx: &mut Tx| {
                    st.close_server_menu(tx, true);
                    if !active && !id.is_empty() {
                        st.connect_to(&id);
                        st.sync_server_error();
                    }
                },
            )
            .lead(dot)
            .trail(trail),
        );
    }

    entries.push(MenuEntry::Separator);
    entries.push(MenuEntry::item(
        "server-menu-add",
        "Add server…",
        Some(&icons::PLUS),
        |st: &mut State, tx: &mut Tx| {
            st.close_server_menu(tx, false);
            st.open_add_server_form(false);
        },
    ));
    entries.push(MenuEntry::item(
        "server-menu-pair",
        "Pair via relay…",
        Some(&icons::LINK),
        |st: &mut State, tx: &mut Tx| {
            st.close_server_menu(tx, false);
            st.open_pairing_from(None, false);
        },
    ));
    entries.push(MenuEntry::item(
        "server-menu-manage",
        "Manage servers…",
        Some(&icons::SETTINGS),
        |st: &mut State, tx: &mut Tx| {
            st.close_server_menu(tx, false);
            st.open_manage_servers();
        },
    ));

    Some(kit::menu(
        theme,
        MenuSpec {
            key: MENU_KEY,
            label: "Servers",
            anchor: MenuAnchor::Key(BAR_KEY.to_owned()),
            width: MENU_WIDTH,
        },
        entries,
        |st: &mut State, tx: &mut Tx| st.close_server_menu(tx, true),
    ))
}
