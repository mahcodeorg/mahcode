//! Gallery "Motion" page showing every reusable motion primitive and variant.

use rune::{El, col, el, row, text};

use super::super::kit::{
    self, Condense, CondenseStage, Look, RingVariant, Shimmer, SnakeBorder, SnakeRing, Sweep,
    Theme, avatar, radius, size, space,
};
use super::{Gallery, section};

const STAGES: [(CondenseStage, &str); 5] = [
    (CondenseStage::Waiting, "waiting"),
    (CondenseStage::Reading, "reading"),
    (CondenseStage::Thinking, "thinking"),
    (CondenseStage::Writing, "writing"),
    (CondenseStage::Finishing, "finishing"),
];

pub fn view(g: &Gallery, theme: &Theme, reduced_motion: bool) -> El {
    let mut row_36 = row().w_full().flex_wrap().gap(space::L).items_end();
    let mut row_96 = row().w_full().flex_wrap().gap(space::L).items_end();
    for (stage, label) in STAGES {
        row_36 = row_36.child(
            col()
                .items_center()
                .gap(space::XS)
                .child(kit::condense(
                    theme,
                    Condense {
                        key: format!("g-cond-36-{label}"),
                        stage,
                        size: 36.0,
                        reduced_motion,
                    },
                ))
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
                .child(kit::condense(
                    theme,
                    Condense {
                        key: format!("g-cond-96-{label}"),
                        stage,
                        size: 96.0,
                        reduced_motion,
                    },
                ))
                .child(
                    text(format!("{label} · 96"))
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                ),
        );
    }

    let card_pair = row()
        .w_full()
        .flex_wrap()
        .gap(space::M)
        .child(
            kit::snake_border(
                theme,
                SnakeBorder {
                    key: "g-snake-card-active".to_owned(),
                    reduced_motion,
                    ..Default::default()
                },
                col()
                    .h(57.0)
                    .px(space::M)
                    .justify_center()
                    .child(kit::shimmer(
                        theme,
                        Shimmer {
                            key: "g-shimmer-card".to_owned(),
                            font: theme.text(size::SMALL, 550.0),
                            color: None,
                            highlight: None,
                            active: true,
                            reduced_motion,
                        },
                        "Working card · 280×60",
                    )),
            )
            .w(280.0),
        )
        .child(
            kit::snake_border(
                theme,
                SnakeBorder {
                    key: "g-snake-card-calm".to_owned(),
                    active: false,
                    reduced_motion,
                    ..Default::default()
                },
                row().h(57.0).px(space::M).center_y().child(
                    text("Calm border · 280×60")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.muted),
                ),
            )
            .w(280.0),
        );

    let face = || avatar::Face {
        name: "Ada",
        icon: "avatar:201",
        color: "purple",
        mood: avatar::Mood::Idle,
        lively: false,
    };
    let mut rings = row().w_full().flex_wrap().gap(space::L).items_end();
    for (variant, vlabel) in [
        (RingVariant::Active, "active"),
        (RingVariant::Calm, "calm"),
        (RingVariant::Static, "static"),
    ] {
        for diam in [32.0, 72.0] {
            rings = rings.child(
                col()
                    .items_center()
                    .gap(space::XS)
                    .child(kit::snake_ring(
                        theme,
                        SnakeRing {
                            key: format!("g-ring-{vlabel}-{diam}"),
                            variant,
                            reduced_motion,
                            ..Default::default()
                        },
                        avatar::view(face(), diam, theme),
                    ))
                    .child(
                        text(format!("{vlabel} · {diam}"))
                            .font(theme.text(size::TINY, 450.0))
                            .color(theme.faint),
                    ),
            );
        }
    }

    let bar_track = el()
        .w_full()
        .h(4.0)
        .radius(radius::PILL)
        .fill(theme.fg.alpha(0.08));
    let sweeps = col()
        .w_full()
        .gap(space::S)
        .child(kit::sweep(
            theme,
            Sweep::bar(true, reduced_motion),
            None,
            bar_track,
        ))
        .child(kit::sweep(
            theme,
            Sweep::row(true, reduced_motion),
            None,
            row()
                .w_full()
                .h(40.0)
                .px(space::M)
                .center_y()
                .radius(radius::M)
                .fill(theme.panel)
                .border(1.0, theme.hairline)
                .child(
                    text("Sweep::row() — 3.0 s, 12%")
                        .font(theme.text(size::SMALL, 450.0))
                        .color(theme.muted),
                ),
        ))
        .child(kit::sweep(
            theme,
            Sweep::row_fast(true, reduced_motion),
            None,
            row()
                .w_full()
                .h(40.0)
                .px(space::M)
                .center_y()
                .radius(radius::M)
                .fill(theme.panel)
                .border(1.0, theme.hairline)
                .child(
                    text("Sweep::row_fast() — 1.8 s, 18%")
                        .font(theme.text(size::SMALL, 450.0))
                        .color(theme.muted),
                ),
        ));

    let shimmers = col()
        .w_full()
        .gap(space::XS)
        .child(kit::shimmer(
            theme,
            Shimmer {
                key: "g-shim-title".to_owned(),
                font: theme.text(size::TITLE, 600.0),
                color: None,
                highlight: None,
                active: true,
                reduced_motion,
            },
            "Shimmer headline (16 px, accent)",
        ))
        .child(kit::shimmer(
            theme,
            Shimmer {
                key: "g-shim-success".to_owned(),
                font: theme.mono(size::SMALL),
                color: Some(theme.muted),
                highlight: Some(theme.success),
                active: true,
                reduced_motion,
            },
            "Shimmer mono (12 px, success highlight)",
        ));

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
            reduced_motion,
            kit::card(theme).padding(space::M).child(
                text("Smooth 300 ms ease-out slide_in card for any child and height.")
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

    let dialog_demo = kit::snake_border(
        theme,
        SnakeBorder {
            key: "g-snake-dialog".to_owned(),
            reduced_motion,
            ..Default::default()
        }
        .wide(),
        col()
            .w_full()
            .h(597.0)
            .padding(space::XL)
            .gap(space::S)
            .child(
                text("Dialog frame · 700×600")
                    .font(theme.text(size::TITLE, 600.0))
                    .color(theme.fg),
            )
            .child(
                text("Same snake_border primitive scales smoothly from compact cards to full dialogs.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap(),
            )
            .child(el().grow(1.0)),
    )
    .w(700.0);

    let mut avatars_row = row()
        .key("g-living-avatars")
        .w_full()
        .flex_wrap()
        .gap(space::L)
        .items_end();
    for (mood, mlabel) in [
        (avatar::Mood::Idle, "idle"),
        (avatar::Mood::Thinking, "thinking"),
        (avatar::Mood::Asking, "asking"),
        (avatar::Mood::Happy, "happy"),
        (avatar::Mood::Sleepy, "sleepy"),
    ] {
        let mface = avatar::Face {
            name: "Ada",
            icon: "avatar:201",
            color: "purple",
            mood,
            lively: false,
        };
        avatars_row = avatars_row.child(
            col()
                .items_center()
                .gap(space::XS)
                .child(avatar::view(mface, 56.0, theme))
                .child(
                    text(mlabel)
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                ),
        );
    }
    for (rkind, rlabel) in [
        (avatar::Ring::Compacting, "compacting-ring"),
        (avatar::Ring::Attention, "attention-ring"),
        (avatar::Ring::Unread, "unread-ring"),
    ] {
        let rface = avatar::Face {
            name: "Bo",
            icon: "avatar:216",
            color: "purple",
            mood: avatar::Mood::Idle,
            lively: false,
        };
        avatars_row = avatars_row.child(
            col()
                .items_center()
                .gap(space::XS)
                .child(avatar::ring(
                    theme,
                    rkind,
                    format!("g-av-ring-{rlabel}"),
                    16.0,
                    avatar::view(rface, 56.0, theme),
                ))
                .child(
                    text(rlabel)
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                ),
        );
    }

    section(
        theme,
        "Motion",
        vec![
            avatars_row,
            row_36,
            row_96,
            card_pair,
            rings,
            sweeps,
            shimmers,
            slide_demo,
            stage_demo,
            dialog_demo,
        ],
    )
}
