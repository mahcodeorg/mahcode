//! Permissions settings page, matching `PermissionsSection.tsx`.

use rune::{El, col};

use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, space};

const MODES: &[(&str, &str, bool)] = &[
    (
        "Ask for approval",
        "The agent asks before editing files or running commands.",
        false,
    ),
    (
        "Accept edits",
        "File edits are applied automatically; commands still ask.",
        false,
    ),
    (
        "Full access",
        "The agent edits files and runs commands without asking.",
        true,
    ),
];

pub fn view(_s: &State, theme: &Theme, phone: bool) -> El {
    let rows = MODES
        .iter()
        .map(|&(title, hint, is_default)| {
            let badge = is_default.then(|| kit::status(theme, Tone::Neutral, "default"));
            kit::setting_row(theme, title, Some(hint), badge)
        })
        .collect();

    let group = kit::settings_group(theme, "Permission modes", None, rows)
        .key("app-settings-permissions-modes");

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Permissions",
            Some("How much freedom agents have in a session."),
            !phone,
        ))
        .child(group)
        .child(kit::notice(
            theme,
            "app-settings-permissions-notice",
            Tone::Neutral,
            "The mode is chosen per session in Bot Settings → General, or from the overview card of a session that is not a bot. The daemon stores a global default, but it cannot be changed from the app yet.",
        ))
}
