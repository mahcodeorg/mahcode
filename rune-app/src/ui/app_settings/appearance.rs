//! Appearance settings page, matching `AppearanceSection.tsx`.

use rune::{El, col, row, text};

use crate::model::app_prefs::{FontSizePref, ThemePref};
use crate::ui::State;
use crate::ui::kit::{self, Segment, Theme, Tone, size, space};

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupByChoice {
    Project,
    Status,
    None,
}

impl GroupByChoice {
    fn from_str(s: &str) -> Self {
        match s {
            "status" => Self::Status,
            "none" => Self::None,
            _ => Self::Project,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Status => "status",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortChoice {
    Manual,
    Name,
    Recent,
}

impl SortChoice {
    fn from_str(s: &str) -> Self {
        match s {
            "name" => Self::Name,
            "recent" => Self::Recent,
            _ => Self::Manual,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Name => "name",
            Self::Recent => "recent",
        }
    }
}

fn responsive_segmented_row(
    theme: &Theme,
    phone: bool,
    title: &str,
    hint: &str,
    desktop_width: Option<f32>,
    control: El,
) -> El {
    if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::S)
            .child(
                col()
                    .w_full()
                    .gap(space::HAIR)
                    .child(
                        text(title.to_owned())
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text(hint.to_owned())
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(col().w_full().child(control))
    } else {
        let wrapped = match desktop_width {
            Some(w) => col().w(w).child(control),
            None => control,
        };
        kit::setting_row(theme, title, Some(hint), Some(wrapped))
    }
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let theme_options = [
        Segment::new(ThemePref::System, "System"),
        Segment::new(ThemePref::Light, "Light"),
        Segment::new(ThemePref::Dark, "Dark"),
    ];
    let mut display_rows = vec![responsive_segmented_row(
        theme,
        phone,
        "Theme",
        "Follow your OS or pin light or dark.",
        Some(216.0),
        kit::segmented(
            theme,
            "app-settings-theme",
            "Theme",
            &theme_options,
            s.app_prefs.theme,
            State::set_theme_pref,
        ),
    )];

    let font_options = [
        Segment::new(FontSizePref::Compact, "Compact"),
        Segment::new(FontSizePref::Default, "Default"),
        Segment::new(FontSizePref::Large, "Large"),
    ];
    display_rows.push(responsive_segmented_row(
        theme,
        phone,
        "Text size",
        "Adjusts interface and transcript scale.",
        Some(232.0),
        kit::segmented(
            theme,
            "app-settings-font-size",
            "Text size",
            &font_options,
            s.app_prefs.font_size,
            State::set_font_size_pref,
        ),
    ));

    let display = kit::settings_group(theme, "Display", None, display_rows)
        .key("app-settings-appearance-display");

    let mut page = col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Appearance",
            Some("Theme, text scale and how the sidebar and panels are laid out."),
            !phone,
        ))
        .child(display);

    let ui_error = s.app_settings.ui_state_error.as_deref().or(s
        .sidebar
        .store
        .ui_state_error
        .as_deref());

    if s.app_settings.ui_state_loading && !s.sidebar.store.ui_state_loaded {
        page = page.child(kit::notice(
            theme,
            "app-settings-appearance-loading",
            Tone::Neutral,
            "Loading layout preferences…",
        ));
        return page;
    }

    if let Some(err) = ui_error {
        page = page.child(
            row()
                .key("app-settings-appearance-error-row")
                .w_full()
                .gap(space::M)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(kit::notice(
                    theme,
                    "app-settings-appearance-error",
                    Tone::Danger,
                    err.to_owned(),
                )))
                .child(kit::button(
                    theme,
                    "app-settings-appearance-retry",
                    "Try again",
                    State::retry_ui_state,
                )),
        );
    }

    if !s.sidebar.store.ui_state_loaded {
        if ui_error.is_none() {
            page = page.child(kit::notice(
                theme,
                "app-settings-appearance-empty",
                Tone::Neutral,
                "Sidebar and panel layout options appear once connected.",
            ));
        }
        return page;
    }

    let sidebar = &s.sidebar.store.ui_state.prefs.sidebar;
    let saving_aside = s.app_settings.ui_state_saving.then(|| {
        text("Saving…")
            .font(theme.text(size::TINY, 500.0))
            .color(theme.muted)
    });

    let group_by_options = [
        Segment::new(GroupByChoice::Project, "Project"),
        Segment::new(GroupByChoice::Status, "Status"),
        Segment::new(GroupByChoice::None, "None"),
    ];
    let sort_options = [
        Segment::new(SortChoice::Manual, "Manual"),
        Segment::new(SortChoice::Name, "Name"),
        Segment::new(SortChoice::Recent, "Recent (rows move)"),
    ];

    let sidebar_group = kit::settings_group(
        theme,
        "Sidebar",
        saving_aside,
        vec![
            responsive_segmented_row(
                theme,
                phone,
                "Group by",
                "How sessions are organised in the tree.",
                Some(216.0),
                kit::segmented(
                    theme,
                    "app-settings-sidebar-group-by",
                    "Group by",
                    &group_by_options,
                    GroupByChoice::from_str(&sidebar.group_by),
                    |st: &mut State, v: GroupByChoice| st.set_sidebar_group_by(v.as_str()),
                ),
            ),
            responsive_segmented_row(
                theme,
                phone,
                "Sort",
                "Order of workspaces and sessions. Only Recent moves them as you work.",
                None,
                kit::segmented(
                    theme,
                    "app-settings-sidebar-sort",
                    "Sort",
                    &sort_options,
                    SortChoice::from_str(&sidebar.sort),
                    |st: &mut State, v: SortChoice| st.set_sidebar_sort(v.as_str()),
                ),
            ),
            kit::setting_row(
                theme,
                "Show archived",
                Some("Include archived sessions in the tree."),
                Some(kit::switch(
                    theme,
                    "app-settings-sidebar-show-archived",
                    "Show archived",
                    sidebar.show_archived,
                    false,
                    State::toggle_sidebar_show_archived,
                )),
            ),
            kit::setting_row(
                theme,
                "Show external worktrees",
                Some("List worktrees created outside mahcode."),
                Some(kit::switch(
                    theme,
                    "app-settings-sidebar-show-external",
                    "Show external worktrees",
                    sidebar.show_external_worktrees,
                    false,
                    State::toggle_sidebar_show_external_worktrees,
                )),
            ),
            kit::setting_row(
                theme,
                "Show empty primary workspace",
                Some("Keep a project's main workspace visible when it has no sessions."),
                Some(kit::switch(
                    theme,
                    "app-settings-sidebar-show-empty-primary",
                    "Show empty primary workspace",
                    sidebar.show_empty_primary,
                    false,
                    State::toggle_sidebar_show_empty_primary,
                )),
            ),
            kit::setting_row(
                theme,
                "Show model names",
                Some("Display each session's model in the tree."),
                Some(kit::switch(
                    theme,
                    "app-settings-sidebar-show-models",
                    "Show model names",
                    sidebar.show_models,
                    false,
                    State::toggle_sidebar_show_models,
                )),
            ),
        ],
    );
    page = page.child(sidebar_group.key("app-settings-appearance-sidebar"));

    let panels_group = kit::settings_group(
        theme,
        "Panels",
        None,
        vec![
            kit::setting_row(
                theme,
                "Sidebar open",
                Some(&format!(
                    "Also toggled with {}.",
                    super::panels::TOGGLE_SIDEBAR_SHORTCUT_LABEL
                )),
                Some(kit::switch(
                    theme,
                    "app-settings-panels-sidebar-open",
                    "Sidebar open",
                    s.app_prefs.sidebar_open,
                    false,
                    State::toggle_panel_sidebar_open,
                )),
            ),
            kit::setting_row(
                theme,
                "Bot overview open",
                Some("The card beside the chat."),
                Some(kit::switch(
                    theme,
                    "app-settings-panels-right-panel-open",
                    "Bot overview open",
                    s.app_prefs.right_panel_open,
                    false,
                    State::toggle_panel_right_panel_open,
                )),
            ),
        ],
    );
    page = page.child(panels_group.key("app-settings-appearance-panels"));

    page
}
