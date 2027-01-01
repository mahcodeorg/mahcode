//! Speed tests for the diff view and card in the debug build:
//! - 1 card with 60 rows
//! - 1 card with 5,000 rows fully shown
//! - 20 open cards of 60 rows each
//!
//! Reports average and p95 frame time over 300 frames while scrolling.
//!
//! The limit is on wall time, so the test is ignored in the full suite, where the tests that run
//! beside it slow it down. CI runs it alone in a step of its own. By hand, in `rune-app/`:
//! `cargo test --test all -- --ignored --exact diff_perf::diff_scroll_perf_debug --nocapture`

use std::time::{Duration, Instant};

use mahcode_app::model::diff::{DiffVerb, tool_diff_for};
use mahcode_app::ui::kit::Theme;
use mahcode_app::ui::kit::diff::{
    DiffCardData, DiffCardStatus, DiffCardView, PreparedFileDiff, diff_card,
};
use rune::{Cx, El, Env, Runtime, ScrollSpec, col};
use serde_json::json;

struct BenchState {
    cards: Vec<DiffCardData>,
    show_all: bool,
}

fn make_write_card(key: &str, lines: usize) -> DiffCardData {
    let content: String = (1..=lines)
        .map(|i| format!("pub fn item_{i}(value: usize) -> usize {{ value + {i} }}"))
        .collect::<Vec<_>>()
        .join("\n");
    let args = json!({ "path": format!("src/{key}.rs"), "content": content });
    let diff = tool_diff_for("write", &args).expect("synthetic write diff");
    DiffCardData {
        key: key.to_owned(),
        verb: DiffVerb::Write,
        status: DiffCardStatus::Done,
        replace_all: false,
        stats: diff.stats,
        files: diff
            .files
            .iter()
            .map(PreparedFileDiff::from_model)
            .collect(),
        hint_path: None,
        output: Some(std::sync::Arc::from(format!("Wrote {lines} lines"))),
        raw_args: Some(std::sync::Arc::from("{}")),
    }
}

fn bench_view(state: &BenchState, cx: &mut Cx<BenchState>) -> El {
    let t0 = Instant::now();
    let theme = Theme::new(cx.env().system_dark);
    let mut list = col().w(860.0).px(16.0).py(16.0).gap(12.0);
    for card in &state.cards {
        let show = [state.show_all];
        list = list.child(diff_card(
            &theme,
            DiffCardView {
                data: card,
                open: true,
                animating: false,
                reduced_motion: false,
                raw_open: false,
                show_all_files: &show,
                show_all_patch_files: false,
                touch: false,
                show_all_badge: true,
                placeholder_rows: None,
                hide_stats: false,
                output_override: None,
                own_selection_group: true,
            },
            |_: &mut BenchState| {},
            |_: &mut BenchState| {},
            |_: &mut BenchState, _, _| {},
            |_: &mut BenchState| {},
        ));
    }
    let out = col().w_full().h_full().fill(theme.canvas).child(
        col()
            .key("bench-scroll")
            .w_full()
            .h_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .items_center()
            .child(list),
    );
    let _ = t0;
    out
}

fn measure_scroll(label: &str, state: BenchState) -> (Duration, Duration) {
    let mut rt = Runtime::new(state, bench_view, (960.0, 820.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    let (sx, sy) = rt.find("bench-scroll").expect("bench scroller");
    let mut raw = Vec::with_capacity(300);
    let mut times = Vec::with_capacity(300);
    for i in 0..300 {
        let dy = if (i / 150) % 2 == 0 { -120.0 } else { 120.0 };
        rt.wheel(sx, sy, dy);
        let t0 = Instant::now();
        rt.frame(1.0 / 60.0);
        let dt = t0.elapsed();
        raw.push(dt);
        times.push(dt);
    }
    times.sort_unstable();
    let total: Duration = times.iter().sum();
    let avg = total / (times.len() as u32);
    let p50 = times[times.len() / 2];
    let p90 = times[((times.len() as f64) * 0.90) as usize];
    let p95 = times[((times.len() as f64) * 0.95) as usize];
    let max = *times.last().unwrap();
    println!(
        "{label}: avg={:.3}ms p50={:.3}ms p90={:.3}ms p95={:.3}ms max={:.3}ms (300 scroll frames)",
        avg.as_secs_f64() * 1000.0,
        p50.as_secs_f64() * 1000.0,
        p90.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0,
        max.as_secs_f64() * 1000.0,
    );
    if label.starts_with("20 cards") {
        let spikes: Vec<_> = raw
            .iter()
            .enumerate()
            .filter(|(_, d)| d.as_secs_f64() * 1000.0 > 8.0)
            .map(|(i, d)| format!("{i}:{:.1}ms", d.as_secs_f64() * 1000.0))
            .collect();
        println!(
            "  spikes (>8ms, count={}): {}",
            spikes.len(),
            spikes.join(", ")
        );
    }
    (avg, p95)
}

#[test]
#[ignore = "times frames: run it alone, see the top of this file"]
fn diff_scroll_perf_debug() {
    measure_scroll(
        "1 card x 60 rows",
        BenchState {
            cards: vec![make_write_card("single-60", 60)],
            show_all: false,
        },
    );
    measure_scroll(
        "1 card x 5000 rows (shown)",
        BenchState {
            cards: vec![make_write_card("single-5000", 5000)],
            show_all: true,
        },
    );
    let twenty = (0..20)
        .map(|i| make_write_card(&format!("card-{i:02}"), 60))
        .collect();
    let (_, p95) = measure_scroll(
        "20 cards x 60 rows",
        BenchState {
            cards: twenty,
            show_all: false,
        },
    );
    assert!(
        p95.as_secs_f64() * 1000.0 < 8.0,
        "20 cards x 60 rows p95 should be < 8ms, got {:.3}ms",
        p95.as_secs_f64() * 1000.0
    );
}
