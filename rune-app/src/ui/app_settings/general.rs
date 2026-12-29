//! General settings page, matching `GeneralSection.tsx`.

use rune::{El, col, text};

use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, size, space};

pub fn view(_s: &State, theme: &Theme, phone: bool) -> El {
    let input_box = kit::settings_group(
        theme,
        "Input Box",
        None,
        vec![kit::setting_row(
            theme,
            "Send message",
            Some("Enter sends, Shift+Enter adds a line."),
            None,
        )],
    );

    let first_steps = kit::settings_group(
        theme,
        "First steps",
        None,
        vec![kit::setting_row(
            theme,
            "Set up mahcode",
            Some("Choose your AI and the utility models, and make a bot."),
            Some(
                text("Web app")
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.faint),
            ),
        )],
    );

    let status_bar = kit::notice(
        theme,
        "app-settings-status-bar-notice",
        Tone::Neutral,
        "Status bar options are not yet in this app.",
    );

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "General",
            Some("Composer behavior, message delivery and the status bar."),
            !phone,
        ))
        .child(input_box)
        .child(first_steps)
        .child(status_bar)
}
