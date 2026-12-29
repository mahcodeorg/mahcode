//! About settings page, matching `AboutSection.tsx`.

use rune::{El, col, text};

use crate::ui::State;
use crate::ui::kit::{self, Theme, size, space};

fn mono_value(theme: &Theme, val: &str) -> El {
    text(val.to_owned())
        .font(theme.mono(size::SMALL))
        .color(theme.muted)
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let app_version = env!("CARGO_PKG_VERSION");
    let daemon_version = s
        .health
        .as_ref()
        .map(|h| h.version.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or("unknown");

    let mut rows = vec![
        kit::setting_row(theme, "App", None, Some(mono_value(theme, "mahcode"))),
        kit::setting_row(
            theme,
            "App version",
            None,
            Some(mono_value(theme, app_version)),
        ),
        kit::setting_row(
            theme,
            "Daemon URL",
            None,
            Some(mono_value(theme, &s.server_address())),
        ),
        kit::setting_row(
            theme,
            "Daemon version",
            None,
            Some(mono_value(theme, daemon_version)),
        ),
    ];

    if let Some(os) = s
        .health
        .as_ref()
        .map(|h| h.os.as_str())
        .filter(|os| !os.is_empty())
    {
        rows.push(kit::setting_row(
            theme,
            "Platform",
            None,
            Some(mono_value(theme, os)),
        ));
    }

    let group = kit::settings_group(theme, "mahcode", None, rows);

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "About",
            Some("Version and host information for the connected daemon."),
            !phone,
        ))
        .child(group)
}
