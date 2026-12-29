//! Step 1 visual sheets: writing loop at 0, 10, 25, 40, 55, 70, 85, and 100% (size 96).
//! Run with: `SNAP_SHEET=writing unset WAYLAND_DISPLAY DISPLAY && capped ./target/debug/examples/snap_step1 --snap <path> --settle --size 1000x360 --theme dark|light`

use mahcode_app::ui::kit::{SummaryStage, Theme, condense_at, size, space};
use rune::{App, AppSpec, Cx, El, col, row, text};

const PCTS: [f64; 8] = [0.0, 0.10, 0.25, 0.40, 0.55, 0.70, 0.85, 1.0];

fn writing_sheet(_: &(), cx: &mut Cx<()>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    let mut strip = row().w_full().flex_wrap().gap(space::L).items_center();
    for pct in PCTS {
        let t_secs = pct * 4.0;
        strip = strip.child(
            col()
                .items_center()
                .gap(space::S)
                .padding(space::S)
                .radius(12.0)
                .fill(theme.panel)
                .border(1.0, theme.hairline)
                .child(condense_at(
                    &theme,
                    SummaryStage::Writing,
                    96.0,
                    t_secs,
                    false,
                ))
                .child(
                    text(format!("{}%", (pct * 100.0).round() as u32))
                        .font(theme.text(size::SMALL, 550.0))
                        .color(theme.fg),
                ),
        );
    }
    col()
        .w_full()
        .h_full()
        .padding(space::XL)
        .gap(space::L)
        .fill(theme.canvas)
        .child(
            text("condense(Writing, size 96) — 4.0 s loop")
                .font(theme.text(size::TITLE, 600.0))
                .color(theme.fg),
        )
        .child(strip)
}

fn motion_page(
    g: &mahcode_app::ui::gallery::Gallery,
    cx: &mut Cx<mahcode_app::ui::gallery::Gallery>,
) -> El {
    let theme = Theme::new(cx.env().system_dark);
    col()
        .w_full()
        .h_full()
        .padding(space::XL)
        .fill(theme.canvas)
        .child(mahcode_app::ui::gallery::motion::view(
            g,
            &theme,
            cx.is_reduced_motion(),
        ))
}

fn main() {
    let mode = std::env::var("SNAP_MODE").unwrap_or_else(|_| "writing".into());
    if mode == "motion" {
        App::new(AppSpec::without_init(
            "motion-page",
            (920.0, 1480.0),
            motion_page,
        ))
        .init(mahcode_app::ui::gallery::Gallery::new)
        .app_id("mahcode-snap-step1-motion")
        .run();
        return;
    }
    App::new(AppSpec::without_init(
        "writing-sheet",
        (1060.0, 260.0),
        writing_sheet,
    ))
    .init(|| ())
    .app_id("mahcode-snap-step1")
    .run();
}
