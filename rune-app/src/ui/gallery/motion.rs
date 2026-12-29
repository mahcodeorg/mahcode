//! Gallery samples for the animated compaction & Bot Context kit components in every state.

use rune::{El, col, row, text};

use super::super::kit::{
    self, RetryInfo, SUMMARY_STEPS, SummaryProgressProps, SummaryStage, Theme, size, space,
};
use super::{Gallery, section};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SampleTab {
    #[default]
    Live,
    Reading,
    History,
}

pub fn view(g: &Gallery, theme: &Theme, reduced_motion: bool) -> El {
    let stages = [
        (SummaryStage::Waiting, "waiting"),
        (SummaryStage::Reading, "reading"),
        (SummaryStage::Thinking, "thinking"),
        (SummaryStage::Writing, "writing"),
        (SummaryStage::Finishing, "finishing"),
    ];
    let mut anim_row = row().w_full().flex_wrap().gap(space::L);
    for (stage, label) in stages {
        anim_row = anim_row.child(
            col()
                .items_center()
                .gap(space::XS)
                .child(kit::summary_animation(theme, stage, 48.0, reduced_motion))
                .child(
                    text(label)
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                ),
        );
    }

    let tabs = [
        kit::Segment::new(SampleTab::Live, "Live"),
        kit::Segment::new(SampleTab::Reading, "Reading (14)"),
        kit::Segment::new(SampleTab::History, "History"),
    ];

    let snakes = row()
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
                    .child(kit::shimmer_text(
                        theme,
                        "g-shimmer",
                        "Compacting context…",
                        theme.text(size::SMALL, 550.0),
                        true,
                        theme.muted,
                        reduced_motion,
                    ))
                    .child(
                        row()
                            .gap(space::S)
                            .center_y()
                            .child(kit::spinner_ring(theme, 12.0, theme.accent))
                            .child(
                                text("Snake border + shimmer + spinner")
                                    .font(theme.text(size::TINY, 400.0))
                                    .color(theme.muted),
                            ),
                    ),
            )
            .grow(1.0)
            .min_w(200.0),
        )
        .child(
            kit::snake_border(
                theme,
                "g-snake-waiting",
                false,
                true,
                false,
                col().padding(space::M).child(
                    text("Waiting (calm border)")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.muted),
                ),
            )
            .grow(1.0)
            .min_w(180.0),
        )
        .child(
            kit::snake_border(
                theme,
                "g-snake-danger",
                false,
                true,
                true,
                col().padding(space::M).child(
                    text("Failed (danger border)")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.danger),
                ),
            )
            .grow(1.0)
            .min_w(180.0),
        );

    let writing_card = kit::summary_progress_card(
        theme,
        SummaryProgressProps {
            key: "g-summary-writing",
            headline: "Summarizing the chat for the new model",
            stage: SummaryStage::Writing,
            elapsed_ms: Some(24_000),
            words: 340,
            retry: None,
            steps: SUMMARY_STEPS,
            hint: "Messages wait until it is done.",
            footnote: "The chat is locked until this finishes.",
            error: None,
            reduced_motion,
        },
        Some(("Cancel", |_: &mut Gallery| {})),
    );

    let retry_card = kit::summary_progress_card(
        theme,
        SummaryProgressProps {
            key: "g-summary-retry",
            headline: "Summarizing the chat for the new model",
            stage: SummaryStage::Reading,
            elapsed_ms: Some(12_000),
            words: 0,
            retry: Some(RetryInfo {
                attempt: 2,
                max_retries: 5,
                retry_in_seconds: 8,
                error: "Rate limited",
            }),
            steps: SUMMARY_STEPS,
            hint: "Messages wait until it is done.",
            footnote: "The chat is locked until this finishes.",
            error: None,
            reduced_motion,
        },
        None::<(&str, fn(&mut Gallery))>,
    );

    let error_card = kit::summary_progress_card(
        theme,
        SummaryProgressProps {
            key: "g-summary-error",
            headline: "Summarizing the chat for the new model",
            stage: SummaryStage::Reading,
            elapsed_ms: None,
            words: 0,
            retry: None,
            steps: SUMMARY_STEPS,
            hint: "",
            footnote: "",
            error: Some("The compactor model returned an empty response."),
            reduced_motion,
        },
        Some(("Dismiss", |_: &mut Gallery| {})),
    );

    let _ = g;
    section(
        theme,
        "Motion, borders & summary progress",
        vec![
            anim_row,
            kit::segmented(
                theme,
                "g-segmented",
                "Gallery tabs",
                &tabs,
                SampleTab::Live,
                |_: &mut Gallery, _| {},
            ),
            snakes,
            writing_card,
            retry_card,
            error_card,
        ],
    )
}
