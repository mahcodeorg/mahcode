//! Appearance settings page, matching `AppearanceSection.tsx`.

use rune::{El, col};

use crate::model::app_prefs::ThemePref;
use crate::ui::State;
use crate::ui::kit::{self, Segment, Theme, space};

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let options = [
        Segment::new(ThemePref::System, "System"),
        Segment::new(ThemePref::Light, "Light"),
        Segment::new(ThemePref::Dark, "Dark"),
    ];

    let display = kit::settings_group(
        theme,
        "Display",
        None,
        vec![kit::setting_row(
            theme,
            "Theme",
            Some("Follow your OS or pin light or dark."),
            Some(col().w(216.0).child(kit::segmented(
                theme,
                "app-settings-theme",
                "Theme",
                &options,
                s.app_prefs.theme,
                State::set_theme_pref,
            ))),
        )],
    );

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Appearance",
            Some("Theme, text scale and how the sidebar and panels are laid out."),
            !phone,
        ))
        .child(display)
}
