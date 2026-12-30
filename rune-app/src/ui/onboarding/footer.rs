//! The guide's buttons under each step.

use rune::{El, col, row};

use super::parts;
use crate::ui::State;
use crate::ui::kit::{self, Theme, icons};

/// Back on the left, the step's own buttons on the right.
pub(super) fn view(
    s: &State,
    theme: &Theme,
    step: usize,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let o = &s.onboarding;
    let busy = o.busy;
    let mut bar = row().w_full().mt(16.0).gap(8.0).flex_wrap().center_y();
    if step > 0 {
        bar = bar.child(back_button(theme, busy));
    }
    if step == 2 {
        let words = if o.draft.personal {
            "Make a project bot instead"
        } else {
            "Make a personal bot instead"
        };
        let toggle = parts::sized(
            theme,
            "setup-personal",
            words,
            parts::Kind::Ghost,
            busy,
            if narrow { 36.0 } else { 44.0 },
            None,
            |s: &mut State| s.setup_toggle_personal(),
        );
        // On a phone it takes its own row, so Back and Create stay together.
        if narrow {
            bar = col().w_full().mt(16.0).gap(8.0).child(toggle).child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(back_button(theme, busy))
                    .child(rune::el().grow(1.0))
                    .child(create_button(s, theme, reduced_motion)),
            );
            return bar;
        }
        bar = bar.child(toggle);
    }
    bar = bar.child(rune::el().grow(1.0));
    if step == 2 {
        bar = bar.child(create_button(s, theme, reduced_motion));
    }
    if step == 0 {
        bar = bar.child(parts::button(
            theme,
            "setup-continue",
            "Continue",
            parts::Kind::Primary,
            s.onboarding.model().is_none(),
            |s: &mut State| s.setup_go(1),
        ));
    }
    if step == 1 {
        let nothing = o.general().is_none() && o.private().is_none();
        let spinner = busy.then(|| kit::spinner_ring(theme, 14.0, theme.accent_fg, reduced_motion));
        bar = bar
            .child(parts::button(
                theme,
                "setup-later",
                "Decide later",
                parts::Kind::Ghost,
                busy,
                |s: &mut State| s.setup_later(),
            ))
            .child(parts::sized(
                theme,
                "setup-continue",
                "Continue",
                parts::Kind::Primary,
                busy || nothing,
                44.0,
                spinner,
                |s: &mut State| s.setup_save_utility(),
            ));
    }
    bar
}

fn back_button(theme: &Theme, busy: bool) -> El {
    parts::sized(
        theme,
        "setup-back",
        "Back",
        parts::Kind::Ghost,
        busy,
        44.0,
        Some(icons::view(&icons::ARROW_LEFT, 16.0, theme.muted)),
        |s: &mut State| s.setup_back(),
    )
}

fn create_button(s: &State, theme: &Theme, reduced_motion: bool) -> El {
    let busy = s.onboarding.busy;
    let spinner = busy.then(|| kit::spinner_ring(theme, 14.0, theme.accent_fg, reduced_motion));
    parts::sized(
        theme,
        "setup-create",
        "Create",
        parts::Kind::Primary,
        busy || !s.onboarding.can_create(),
        44.0,
        spinner,
        |s: &mut State| s.setup_create(),
    )
}
