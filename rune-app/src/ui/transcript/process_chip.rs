//! Small non-interactive pill chip on the tool call row (or closed group head)
//! whose command started a background process.

use rune::{El, row, text};

use crate::ui::kit::{self, Theme, radius};

/// Text of a process chip; the spoken label always uses the full form.
/// Narrow layouts keep only the short status word so the command retains room.
pub fn label(status: &str, narrow: bool) -> String {
    if narrow {
        status.to_owned()
    } else {
        format!("background process · {status}")
    }
}

/// Renders the 20 px pill chip with no layer effects.
pub fn view(
    theme: &Theme,
    key_suffix: &str,
    status: &str,
    exit_code: Option<i64>,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let running = status == "running";
    let failed = (status == "exited" && exit_code != Some(0)) || status == "killed";
    let (fg, border, fill) = if running {
        (
            theme.accent,
            theme.accent.alpha(0.30),
            Some(theme.accent.alpha(0.10)),
        )
    } else if failed {
        (theme.danger.alpha(0.90), theme.danger.alpha(0.30), None)
    } else {
        (theme.faint, theme.border, None)
    };

    let mut chip = row()
        .key(format!("proc-chip-{key_suffix}"))
        .h(20.0)
        .px(6.0)
        .gap(4.0)
        .center_y()
        .radius(radius::PILL)
        .border(1.0, border)
        .shrink_by(0.0);
    if let Some(bg) = fill {
        chip = chip.fill(bg);
    }
    if running {
        chip = chip.child(kit::pulse_dot(
            format!("proc-dot-{key_suffix}"),
            6.0,
            theme.working,
            true,
            reduced_motion,
        ));
    }
    chip.child(
        text(label(status, narrow))
            .font(theme.text(11.0, 400.0))
            .color(fg),
    )
}
