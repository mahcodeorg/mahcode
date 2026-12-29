//! Live-element contact sheet helper for Step 1b review.
//! Every scene renders the real kit element; Rune's `--strip` or `--at` advances the live clock.

use mahcode_app::ui::gallery;
use mahcode_app::ui::kit::{
    self, Condense, CondenseStage, RingVariant, Shimmer, SnakeBorder, SnakeRing, Sweep, Theme,
    avatar, radius, size, space,
};
use rune::{App, AppSpec, Cx, El, col, el, row, text};

#[derive(Default)]
struct SlideDemo {
    open: bool,
    step: usize,
}

fn scene_view(st: &SlideDemo, cx: &mut Cx<SlideDemo>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "condense-writing-96".into());
    let bg = col()
        .w_full()
        .h_full()
        .center()
        .fill(theme.canvas)
        .padding(space::L);

    let face = avatar::Face {
        name: "Ada",
        icon: "avatar:201",
        color: "purple",
        mood: avatar::Mood::Idle,
        lively: false,
    };

    match scene.as_str() {
        "condense-writing-36" => bg.child(kit::condense(
            &theme,
            Condense {
                key: "cw36".into(),
                stage: CondenseStage::Writing,
                size: 36.0,
                reduced_motion: false,
            },
        )),
        "condense-writing-96" => bg.child(kit::condense(
            &theme,
            Condense {
                key: "cw96".into(),
                stage: CondenseStage::Writing,
                size: 96.0,
                reduced_motion: false,
            },
        )),
        "condense-reading" => bg.child(kit::condense(
            &theme,
            Condense {
                key: "cr96".into(),
                stage: CondenseStage::Reading,
                size: 96.0,
                reduced_motion: false,
            },
        )),
        "condense-finishing" => bg.child(kit::condense(
            &theme,
            Condense {
                key: "cf96".into(),
                stage: CondenseStage::Finishing,
                size: 96.0,
                reduced_motion: false,
            },
        )),
        "snake-border" => bg.child(
            kit::snake_border(
                &theme,
                SnakeBorder {
                    key: "sb".into(),
                    ..Default::default()
                },
                row().h(57.0).px(space::M).center_y().child(
                    text("snake_border · 280×60")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                ),
            )
            .w(280.0),
        ),
        "ring-active" => bg.child(kit::snake_ring(
            &theme,
            SnakeRing {
                key: "ra".into(),
                variant: RingVariant::Active,
                ..Default::default()
            },
            avatar::view(face, 72.0, &theme),
        )),
        "ring-calm" => bg.child(kit::snake_ring(
            &theme,
            SnakeRing {
                key: "rc".into(),
                variant: RingVariant::Calm,
                ..Default::default()
            },
            avatar::view(face, 72.0, &theme),
        )),
        "shimmer-3x" => bg.child(
            col().center().child(
                kit::shimmer(
                    &theme,
                    Shimmer {
                        key: "sh".into(),
                        font: theme.text(14.0, 600.0),
                        color: None,
                        highlight: None,
                        active: true,
                        reduced_motion: false,
                    },
                    "Compacting…",
                )
                .scale(3.0),
            ),
        ),
        "sweep-bar" => bg.child(
            col().w(240.0).child(kit::sweep(
                &theme,
                Sweep::bar(true, false),
                None,
                el().w_full()
                    .h(8.0)
                    .radius(radius::PILL)
                    .fill(theme.fg.alpha(0.10)),
            )),
        ),
        "sweep-row" => bg.child(
            col().w(260.0).child(kit::sweep(
                &theme,
                Sweep::row_fast(true, false),
                None,
                row()
                    .w_full()
                    .h(44.0)
                    .px(space::M)
                    .center_y()
                    .radius(radius::M)
                    .fill(theme.panel)
                    .border(1.0, theme.hairline)
                    .child(
                        text("Running row")
                            .font(theme.text(size::SMALL, 500.0))
                            .color(theme.muted),
                    ),
            )),
        ),
        "slide-in-open" | "slide-in-close" => bg.child(
            col()
                .w(240.0)
                .gap(space::S)
                .child(row().justify_end().child(kit::small_button(
                    &theme,
                    "trigger",
                    None,
                    if st.open { "Close" } else { "Open" },
                    kit::Look::Quiet,
                    |s: &mut SlideDemo| s.open = !s.open,
                )))
                .child(kit::slide_in(
                    "sl",
                    st.open,
                    false,
                    kit::card(&theme).h(64.0).center().child(
                        text("Sliding card")
                            .font(theme.text(size::SMALL, 500.0))
                            .color(theme.fg),
                    ),
                )),
        ),
        "stage-in" => {
            let label = format!("Stage {}", st.step);
            bg.child(
                col()
                    .items_center()
                    .gap(space::S)
                    .child(kit::stage_in(
                        &theme,
                        format!("stg-{}", st.step),
                        &label,
                        size::BODY,
                        theme.fg,
                        false,
                    ))
                    .child(kit::small_button(
                        &theme,
                        "trigger",
                        None,
                        "Next",
                        kit::Look::Quiet,
                        |s: &mut SlideDemo| s.step += 1,
                    )),
            )
        }
        _ => bg.child(text("unknown scene")),
    }
}

fn motion_gallery(g: &gallery::Gallery, cx: &mut Cx<gallery::Gallery>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    col()
        .w_full()
        .h_full()
        .padding(space::XL)
        .fill(theme.canvas)
        .child(gallery::motion::view(g, &theme, cx.is_reduced_motion()))
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "condense-writing-96".into());
    if scene == "gallery" {
        App::new(AppSpec::without_init(
            "gallery",
            (920.0, 1480.0),
            motion_gallery,
        ))
        .init(gallery::Gallery::new)
        .app_id("mahcode-snap-1b-gallery")
        .run();
        return;
    }
    let init_open = scene == "slide-in-close";
    App::new(AppSpec::without_init("step1b", (360.0, 140.0), scene_view))
        .init(move || SlideDemo {
            open: init_open,
            step: 0,
        })
        .app_id("mahcode-snap-1b")
        .run();
}
