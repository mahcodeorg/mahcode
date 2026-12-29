#![allow(dead_code)]

use rune::Mods;

/// Primary shortcut modifier: Cmd (+ Logo) on macOS/iOS, Ctrl (+ Cmd) elsewhere.
pub fn primary_mods() -> Mods {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        }
    } else {
        Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        }
    }
}
