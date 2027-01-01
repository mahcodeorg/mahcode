//! The "Scan QR code" button of the pairing window, as in
//! `frontend/src/components/servers/QrScanButton.tsx`.

use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{self, Theme, icons, radius, size, space, spinner_ring};

pub const SCAN_KEY: &str = "pair-scan";
pub const SETTINGS_KEY: &str = "pair-camera-settings";

/// Full width secondary button. While the scanner is open it shows a spinner and does nothing.
pub fn button(theme: &Theme, scanning: bool, reduced_motion: bool) -> El {
    let mark = if scanning {
        spinner_ring(theme, 16.0, theme.muted, reduced_motion)
    } else {
        icons::view(&icons::QR_CODE, 16.0, theme.fg)
    };
    let button = kit::focusable(row(), theme)
        .key(SCAN_KEY)
        .w_full()
        .h(40.0)
        .shrink_by(0.0)
        .px(space::L)
        .gap(space::S)
        .radius(radius::L)
        .center()
        .role("button")
        .label("Scan QR code")
        .fill(theme.raised)
        .border(1.0, theme.border)
        .child(mark)
        .child(
            text("Scan QR code")
                .font(theme.text(size::UI, 500.0))
                .color(if scanning { theme.muted } else { theme.fg }),
        );
    if scanning {
        button.disabled(true)
    } else {
        button
            .hover_fill(theme.border)
            .on_press(|st: &mut State| st.start_qr_scan())
    }
}

/// The way to the app's page in the system's settings, under the "camera access is off" message.
pub fn settings_button(theme: &Theme) -> El {
    col().w_full().items_start().child(kit::small_button(
        theme,
        SETTINGS_KEY,
        Some(&icons::SETTINGS),
        "Open Settings",
        kit::Look::Quiet,
        |st: &mut State| {
            if let Some(scanner) = &st.qr_scanner {
                scanner.open_settings();
            }
        },
    ))
}
