//! Popover menu for sidebar grouping, sorting, filtering, and visibility toggles.
//! Matches `frontend/src/components/sidebar/SidebarOptionsMenu.tsx`.

use rune::{Align, Color, El, ScrollSpec, Shadow, Side, Tx, col, row, text};

use super::super::State;
use super::super::kit::{self, Theme, focusable, icons, radius, size, space};

pub const MENU_KEY: &str = "sidebar-options-menu";
pub const ANCHOR_KEY: &str = "sidebar-options-btn";
const FOOTER_ANCHOR_KEY: &str = "sidebar-footer";
const WIDTH: f32 = 240.0;

const GROUP_BY: &[(&str, &str)] = &[
    ("project", "Project"),
    ("status", "Status"),
    ("none", "None"),
];

const SORT_BY: &[(&str, &str)] = &[
    ("manual", "Manual"),
    ("name", "Name"),
    ("recent", "Recent (rows move)"),
];

const FILTER_BY: &[(&str, &str)] = &[("all", "All"), ("active", "Active"), ("unread", "Unread")];

#[derive(Clone, Copy)]
enum ToggleKind {
    Archived,
    ExternalWorktrees,
    EmptyPrimary,
    Models,
}

const TOGGLES: &[(ToggleKind, &str, &str)] = &[
    (ToggleKind::Archived, "opt-show-archived", "Show archived"),
    (
        ToggleKind::ExternalWorktrees,
        "opt-show-external",
        "Show external worktrees",
    ),
    (
        ToggleKind::EmptyPrimary,
        "opt-show-empty",
        "Show empty primary",
    ),
    (ToggleKind::Models, "opt-show-models", "Show models"),
];

impl State {
    pub fn toggle_sidebar_options(&mut self) {
        self.sidebar.options_open = !self.sidebar.options_open;
    }

    pub fn close_sidebar_options(&mut self, tx: &mut Tx, restore_focus: bool) {
        if !self.sidebar.options_open {
            return;
        }
        self.sidebar.options_open = false;
        if restore_focus {
            tx.return_focus(ANCHOR_KEY, tx.by_keys());
        }
    }
}

fn section_label(theme: &Theme, title: &str) -> El {
    row().w_full().px(space::S).pb(space::XS).child(
        text(title.to_uppercase())
            .font(theme.text(size::MICRO, 600.0).tracking(0.6))
            .color(theme.muted),
    )
}

fn option_row(
    theme: &Theme,
    key: String,
    label: &str,
    checked: bool,
    disabled: bool,
    role: &'static str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let mut item = focusable(row(), theme)
        .key(key)
        .w_full()
        .h(24.0)
        .px(space::S)
        .gap(space::S)
        .center_y()
        .radius(radius::S)
        .role(role)
        .checked(checked)
        .label(label.to_owned())
        .disabled(disabled)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, if checked { 500.0 } else { 400.0 }))
                .color(if disabled { theme.faint } else { theme.fg })
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if !disabled {
        item = item.hover_fill(theme.hover).on_press(on_press);
    }
    if checked {
        item = item.child(icons::view(
            &icons::TICK,
            13.0,
            if disabled { theme.faint } else { theme.fg },
        ));
    }
    item
}

/// Renders the `Display options` popover when open.
pub fn overlay(s: &State, theme: &Theme, _width: f32, height: f32) -> Option<El> {
    if !s.sidebar.options_open {
        return None;
    }
    let loaded = s.sidebar.store.ui_state_loaded;
    let disabled = !loaded;
    let prefs = &s.sidebar.store.ui_state.prefs.sidebar;

    let header = row()
        .w_full()
        .px(space::M)
        .pt(space::S)
        .pb(6.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(
            text("Display options")
                .font(theme.text(size::SMALL, 600.0))
                .color(theme.fg)
                .grow(1.0),
        )
        .child(
            kit::icon_button(
                theme,
                "sidebar-options-close",
                &icons::CLOSE,
                "Close options",
                |st: &mut State, tx: &mut Tx| st.close_sidebar_options(tx, true),
            )
            .size(22.0, 22.0),
        );

    let mut group_sec = col().w_full().px(6.0).pt(space::S).gap(space::HAIR);
    group_sec = group_sec.child(section_label(theme, "Group by"));
    for &(val, label) in GROUP_BY {
        let checked = prefs.group_by == val;
        group_sec = group_sec.child(option_row(
            theme,
            format!("opt-group-{val}"),
            label,
            checked,
            disabled,
            "menuitemradio",
            move |st: &mut State| st.set_sidebar_group_by(val),
        ));
    }

    let mut sort_sec = col()
        .w_full()
        .mt(space::S)
        .px(6.0)
        .pt(space::S)
        .gap(space::HAIR)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline);
    sort_sec = sort_sec.child(section_label(theme, "Sort"));
    for &(val, label) in SORT_BY {
        let checked = prefs.sort == val;
        sort_sec = sort_sec.child(option_row(
            theme,
            format!("opt-sort-{val}"),
            label,
            checked,
            disabled,
            "menuitemradio",
            move |st: &mut State| st.set_sidebar_sort(val),
        ));
    }

    let mut filter_sec = col()
        .w_full()
        .mt(space::S)
        .px(6.0)
        .pt(space::S)
        .gap(space::HAIR)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline);
    filter_sec = filter_sec.child(section_label(theme, "Filter"));
    for &(val, label) in FILTER_BY {
        let checked = prefs.filter == val;
        filter_sec = filter_sec.child(option_row(
            theme,
            format!("opt-filter-{val}"),
            label,
            checked,
            disabled,
            "menuitemradio",
            move |st: &mut State| st.set_sidebar_filter(val),
        ));
    }

    let mut show_sec = col()
        .w_full()
        .mt(space::S)
        .px(6.0)
        .pt(space::S)
        .pb(space::S)
        .gap(space::HAIR)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline);
    show_sec = show_sec.child(section_label(theme, "Show"));
    for &(kind, key, label) in TOGGLES {
        let checked = match kind {
            ToggleKind::Archived => prefs.show_archived,
            ToggleKind::ExternalWorktrees => prefs.show_external_worktrees,
            ToggleKind::EmptyPrimary => prefs.show_empty_primary,
            ToggleKind::Models => prefs.show_models,
        };
        show_sec = show_sec.child(option_row(
            theme,
            key.to_owned(),
            label,
            checked,
            disabled,
            "menuitemcheckbox",
            move |st: &mut State| match kind {
                ToggleKind::Archived => st.toggle_sidebar_show_archived(),
                ToggleKind::ExternalWorktrees => st.toggle_sidebar_show_external_worktrees(),
                ToggleKind::EmptyPrimary => st.toggle_sidebar_show_empty_primary(),
                ToggleKind::Models => st.toggle_sidebar_show_models(),
            },
        ));
    }

    let notice = (!loaded).then(|| {
        row().w_full().px(space::S).pt(space::S).child(kit::notice(
            theme,
            "opt-ui-state-notice",
            kit::Tone::Neutral,
            "Display options are synced from the daemon and can be changed once connected.",
        ))
    });

    let body = theme.kit.scroll_bar(
        col()
            .w_full()
            .max_h((height - 104.0).max(160.0))
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .children(notice)
            .child(group_sec)
            .child(sort_sec)
            .child(filter_sec)
            .child(show_sec),
    );

    let card = col()
        .key(MENU_KEY)
        .w(WIDTH)
        .min_h(0.0)
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .role("dialog")
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .modal_tx(true, |st: &mut State, tx: &mut Tx| {
            st.close_sidebar_options(tx, true)
        })
        .child(header)
        .child(body)
        .anchored_fit(FOOTER_ANCHOR_KEY, Side::Top, Align::Start, space::XS);

    Some(card)
}
