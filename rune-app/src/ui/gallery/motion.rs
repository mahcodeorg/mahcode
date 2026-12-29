//! Gallery "Motion" page showing Step 1 animation building blocks in every state.

use rune::{El, col, row, text};

use super::super::kit::{self, Look, SummaryStage, Theme, size, space};
use super::{Gallery, section};

const STAGES: [(SummaryStage, &str); 5] = [
    (SummaryStage::Waiting, "waiting"),
    (SummaryStage::Reading, "reading"),
    (SummaryStage::Thinking, "thinking"),
    (SummaryStage::Writing, "writing"),
    (SummaryStage::Finishing, "finishing"),
];

pub fn view(g: &Gallery, theme: &Theme, reduced_motion: bool) -> El {
    let mut row_36 = row().w_full().flex_wrap().gap(space::L).items_end();
    let mut row_96 = row().w_full().flex_wrap().gap(space::L).items_end();
    for (stage, label) in STAGES {
        row_36 = row_36.child(
            col()
                .items_center()
                .gap(space::XS)
                .child(kit::summary_animation(theme, stage, 36.0, reduced_motion))
                .child(
                    text(format!("{label} · 36"))
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                ),
        );
        row_96 = row_96.child(
            col()
                .items_center()
                .gap(space::XS)
                .child(kit::summary_animation(theme, stage, 96.0, reduced_motion))
                .child(
                    text(format!("{label} · 96"))
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                ),
        );
    }

    let borders = row()
        .w_full()
        .flex_wrap()
        .gap(space::M)
        .child(
            kit::snake_border(
                theme,
                "g-snake-lively",
                true,
                true,
                false,
                col()
                    .padding(space::M)
                    .gap(space::XS)
                    .child(kit::shimmer_text(
                        theme,
                        "g-shimmer-live",
                        "Compacting context…",
                        theme.text(size::SMALL, 550.0),
                        true,
                        theme.fg,
                        reduced_motion,
                    ))
                    .child(
                        text("Lively snake border (2.2s linear)")
                            .font(theme.text(size::TINY, 400.0))
                            .color(theme.muted),
                    ),
            )
            .grow(1.0)
            .min_w(220.0),
        )
        .child(
            kit::snake_border(
                theme,
                "g-snake-calm",
                false,
                true,
                false,
                col()
                    .padding(space::M)
                    .gap(space::XS)
                    .child(
                        text("Calm hairline border")
                            .font(theme.text(size::SMALL, 550.0))
                            .color(theme.muted),
                    )
                    .child(
                        text("Same outer size, no movement")
                            .font(theme.text(size::TINY, 400.0))
                            .color(theme.faint),
                    ),
            )
            .grow(1.0)
            .min_w(220.0),
        );

    let slide_demo = col()
        .w_full()
        .gap(space::S)
        .child(row().w_full().child(kit::small_button(
            theme,
            "g-slide-toggle",
            None,
            if g.motion_slide_open {
                "Hide slide_in card"
            } else {
                "Show slide_in card"
            },
            Look::Quiet,
            |g: &mut Gallery| g.motion_slide_open = !g.motion_slide_open,
        )))
        .child(kit::slide_in(
            "g-slide-card",
            g.motion_slide_open,
            kit::card(theme).padding(space::M).child(
                text("Smooth 300 ms ease-out slide_in card. Content stays mounted while closing.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap(),
            ),
        ));

    let (active_stage, active_label) = STAGES[g.motion_stage_index % STAGES.len()];
    let stage_demo = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(kit::small_button(
            theme,
            "g-stage-next",
            None,
            "Next stage_in",
            Look::Quiet,
            |g: &mut Gallery| g.motion_stage_index = (g.motion_stage_index + 1) % STAGES.len(),
        ))
        .child(kit::stage_in(
            theme,
            format!("g-stage-{}", active_stage.as_str()),
            &format!("Stage: {active_label}"),
            size::SMALL,
            theme.fg,
            reduced_motion,
        ));

    section(
        theme,
        "Motion",
        vec![row_36, row_96, borders, slide_demo, stage_demo],
    )
}
