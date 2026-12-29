//! Keyboard settings page, matching `KeyboardSection.tsx` for the shortcuts handled in this app.

use rune::{El, col, row, text};

use crate::ui::State;
use crate::ui::kit::{self, Theme, radius, size, space};

struct ShortcutDoc {
    label: &'static str,
    keys: &'static str,
}

const MACOS: bool = cfg!(target_os = "macos");

const COMPOSER_ENTER: &[ShortcutDoc] = &[
    ShortcutDoc {
        label: "Send message",
        keys: "Enter",
    },
    ShortcutDoc {
        label: "Add a new line",
        keys: if MACOS { "⇧Enter" } else { "Shift+Enter" },
    },
];

const COMPOSER_MOD_ENTER: &[ShortcutDoc] = &[
    ShortcutDoc {
        label: "Send message",
        keys: if MACOS { "⌘Enter" } else { "Ctrl+Enter" },
    },
    ShortcutDoc {
        label: "Add a new line",
        keys: "Enter",
    },
];

const WORKSPACE_SHORTCUTS: &[ShortcutDoc] = &[ShortcutDoc {
    label: "Toggle sidebar",
    keys: super::panels::TOGGLE_SIDEBAR_SHORTCUT_LABEL,
}];

const PICKER_SHORTCUTS: &[ShortcutDoc] = &[
    ShortcutDoc {
        label: "Move selection",
        keys: "↑ / ↓",
    },
    ShortcutDoc {
        label: "Providers \u{2194} models (empty search)",
        keys: if MACOS {
            "← / → or Tab / ⇧Tab"
        } else {
            "← / → or Tab / Shift+Tab"
        },
    },
    ShortcutDoc {
        label: "Reasoning effort (empty search)",
        keys: if MACOS {
            "⇧← / ⇧→"
        } else {
            "Shift+Left / Shift+Right"
        },
    },
    ShortcutDoc {
        label: "Choose model",
        keys: "Enter",
    },
    ShortcutDoc {
        label: "Close picker",
        keys: "Esc",
    },
];

const SERVER_SHORTCUTS: &[ShortcutDoc] = &[ShortcutDoc {
    label: "Switch server",
    keys: if MACOS { "⌘1…9" } else { "Ctrl+1…9" },
}];

const DIALOG_SHORTCUTS: &[ShortcutDoc] = &[
    ShortcutDoc {
        label: "Close dialog or menu",
        keys: "Esc",
    },
    ShortcutDoc {
        label: "Navigate menu",
        keys: "↑ / ↓ / Home / End",
    },
    ShortcutDoc {
        label: "Toggle switch",
        keys: "Space / Enter",
    },
    ShortcutDoc {
        label: "Switch tab or segment",
        keys: "← / →",
    },
];

fn keycap(theme: &Theme, keys: &str) -> El {
    row()
        .px(space::S)
        .py(3.0)
        .radius(radius::S)
        .fill(theme.fg.alpha(0.06))
        .border(1.0, theme.fg.alpha(0.08))
        .child(
            text(keys.to_owned())
                .font(theme.mono(size::TINY))
                .color(theme.muted),
        )
}

fn shortcut_group(theme: &Theme, title: &str, items: &[ShortcutDoc]) -> El {
    let rows = items
        .iter()
        .map(|doc| kit::setting_row(theme, doc.label, None, Some(keycap(theme, doc.keys))))
        .collect();
    kit::settings_group(theme, title, None, rows)
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let composer = if s.app_prefs.send_on_enter {
        COMPOSER_ENTER
    } else {
        COMPOSER_MOD_ENTER
    };
    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Keyboard",
            Some("Shortcuts handled in this app. Rebinding is not supported yet."),
            !phone,
        ))
        .child(shortcut_group(theme, "Workspace", WORKSPACE_SHORTCUTS))
        .child(shortcut_group(theme, "Composer", composer))
        .child(shortcut_group(theme, "Servers", SERVER_SHORTCUTS))
        .child(shortcut_group(theme, "Model picker", PICKER_SHORTCUTS))
        .child(shortcut_group(
            theme,
            "Dialogs & controls",
            DIALOG_SHORTCUTS,
        ))
}
