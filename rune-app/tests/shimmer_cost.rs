//! Benchmark helper for measuring instructions retired across 1, 20, and 100 visible running
//! shimmer rows (~40-character titles). Set `SHIMMER_COST_ROWS=1|20|100` when running under
//! `/usr/bin/time -l`.

use mahcode_app::ui::kit::{self, Shimmer, Theme};
use rune::{App, AppSpec, Env, col};

#[derive(Clone)]
struct CostState {
    rows: usize,
}

fn cost_view(s: &CostState, _: &mut rune::Cx<CostState>) -> rune::El {
    let theme = Theme::new(true);
    let font = theme.text(13.0, 400.0);
    let mut list = col().w_full().gap(2.0).padding(8.0);
    for i in 0..s.rows {
        let title = format!("Investigate layout shift on row {i:03} ok");
        list = list.child(kit::shimmer(
            &theme,
            Shimmer {
                key: format!("cost-row-{i}"),
                font,
                color: Some(theme.muted),
                highlight: Some(theme.fg),
                active: true,
                reduced_motion: false,
            },
            &title,
        ));
    }
    list
}

#[test]
#[ignore = "manual /usr/bin/time -l benchmark for 1/20/100 running shimmer rows"]
fn shimmer_cost_visible_running_rows() {
    let rows: usize = std::env::var("SHIMMER_COST_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let height = (rows as f32 * 22.0 + 32.0).max(120.0);
    let spec = AppSpec::without_init("shimmer_cost", (400.0, height), cost_view);
    let mut rt = App::new(spec)
        .init(move || CostState { rows })
        .headless_runtime((400.0, height), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.animating());
}
