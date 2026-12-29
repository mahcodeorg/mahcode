//! Panel layout helpers bridging window-wide `AppPrefs` with `ui/mod.rs`.

use rune::{El, IntoPressHandler, Key, Mods};

use crate::model::app_prefs::AppPrefs;
use crate::ui::kit::{self, Theme, icons};
use crate::ui::overview::{Overview, Place};

/// Whether the left sidebar should be shown at wide window widths.
/// On narrow windows (`!wide`), list and chat take turns so this has no effect.
pub fn sidebar_visible(prefs: &AppPrefs, wide: bool) -> bool {
    wide && prefs.sidebar_open
}

/// Width reserved for the left sidebar when computing chat/picker width.
pub fn sidebar_inset(prefs: &AppPrefs, wide: bool, sidebar_width: f32) -> f32 {
    if sidebar_visible(prefs, wide) {
        sidebar_width
    } else {
        0.0
    }
}

/// Syncs `AppPrefs::right_panel_open` into the beside-chat overview state.
pub fn sync_right_panel(prefs: &AppPrefs, overview: &mut Overview) {
    overview.set_open(Place::Beside, prefs.right_panel_open);
}

/// Human-readable label for the toggle-sidebar shortcut (`⌘B` on macOS, `Ctrl+B` elsewhere).
pub const TOGGLE_SIDEBAR_SHORTCUT_LABEL: &str = if cfg!(target_os = "macos") {
    "⌘B"
} else {
    "Ctrl+B"
};

/// Whether `key` + `mods` is the `Mod+B` shortcut to toggle the sidebar (matching `keymap.ts`).
pub fn is_toggle_sidebar_shortcut(key: &Key, mods: Mods) -> bool {
    let mod_key = if cfg!(target_os = "macos") {
        mods.cmd && !mods.ctrl
    } else {
        mods.ctrl && !mods.cmd
    };
    mod_key
        && !mods.alt
        && !mods.shift
        && matches!(key, Key::Text(s) if s.eq_ignore_ascii_case("b"))
}

/// Visible "Show sidebar" button shown when the sidebar is hidden on wide windows.
pub fn show_sidebar_button<S: 'static>(theme: &Theme, on_press: impl IntoPressHandler<S>) -> El {
    kit::icon_button(
        theme,
        "show-sidebar",
        &icons::CHEVRON_RIGHT,
        "Show sidebar",
        on_press,
    )
}
